//! A solution file's projects, read from its text alone (the C# and F#
//! pack's rung 5, `docs/csharp.md` "Rung 5: build"; decision 6: "read from
//! files first"). Three formats, each as the .NET SDK 10.0.404 writes it
//! (`dotnet new sln`, `dotnet sln add`, seen):
//!
//! - `.sln`, the text format: a line a project,
//!   `Project("{<type>}") = "<name>", "<path>", "{<id>}"`, the path
//!   relative to the solution with `\` between its parts; a solution
//!   folder is such a line too, of the type
//!   `{2150E333-8FDC-42A3-9474-1A3956D46DE8}`, its `path` its name; which
//!   folder a project is shown in is `GlobalSection(NestedProjects)`'s
//!   `{<project>} = {<folder>}` lines.
//! - `.slnx`, the XML one (SDK 10's default): `<Project Path="...">`
//!   elements, inside a `<Folder Name="/src/">` where it is shown in one.
//! - `.slnf`, a solution filter (JSON): `{"solution": {"path": "App.sln",
//!   "projects": ["src\\App\\App.csproj"]}}`, the paths relative to the
//!   solution it names: the solution's projects that the filter lists.
//!
//! Nothing is run and nothing is evaluated: a project a solution names
//! through an MSBuild property is not found.

use crate::testing::cc::xml::{tokens, Token};
use std::path::{Component, Path, PathBuf};

/// The extensions of a solution file, lower case.
pub const EXTENSIONS: [&str; 3] = ["sln", "slnx", "slnf"];

/// The type of a `.sln`'s solution folder.
const FOLDER_TYPE: &str = "2150E333-8FDC-42A3-9474-1A3956D46DE8";

/// A project a solution lists.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Listed {
    /// The name the solution gives it, else its file's stem.
    pub name: String,
    /// Its file, absolute where the solution's path is.
    pub path: PathBuf,
    /// The solution folders it is shown in, outermost first (`src`).
    pub folders: Vec<String>,
}

/// Whether `path` names a solution file.
pub fn is_solution(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| EXTENSIONS.iter().any(|x| e.eq_ignore_ascii_case(x)))
}

/// A path as a solution writes it (`src\App\App.csproj`) against `dir`,
/// its `.` and `..` parts taken out.
pub fn under(dir: &Path, written: &str) -> PathBuf {
    let mut out = dir.to_path_buf();
    for part in Path::new(&written.replace('\\', "/")).components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            Component::Normal(p) => out.push(p),
            Component::RootDir | Component::Prefix(_) => out = PathBuf::from(part.as_os_str()),
        }
    }
    out
}

fn stem(path: &Path) -> String {
    path.file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// The quoted strings of a `.sln` line, in order.
fn quoted(line: &str) -> Vec<&str> {
    line.split('"').skip(1).step_by(2).collect()
}

/// The projects of a `.sln`'s text, the solution being in `dir`.
pub fn sln(text: &str, dir: &Path) -> Vec<Listed> {
    // (type, name, path, id) of each `Project(...)` line.
    let mut rows: Vec<(String, String, String, String)> = Vec::new();
    let mut parents: Vec<(String, String)> = Vec::new();
    let mut nested = false;
    for line in text.lines() {
        let line = line.trim().trim_start_matches('\u{feff}');
        if line.starts_with("Project(") {
            if let [kind, name, path, id] = quoted(line).as_slice() {
                let bare = |s: &str| s.trim_matches(['{', '}']).to_ascii_uppercase();
                rows.push((bare(kind), name.to_string(), path.to_string(), bare(id)));
            }
        } else if line.starts_with("GlobalSection(NestedProjects)") {
            nested = true;
        } else if line.starts_with("EndGlobalSection") {
            nested = false;
        } else if nested {
            if let Some((child, parent)) = line.split_once('=') {
                let bare = |s: &str| s.trim().trim_matches(['{', '}']).to_ascii_uppercase();
                parents.push((bare(child), bare(parent)));
            }
        }
    }
    let folders_of = |id: &str| {
        let mut out = Vec::new();
        let mut at = id.to_string();
        // A cycle in a mangled file ends at the rows' count.
        for _ in 0..rows.len() {
            let Some((_, parent)) = parents.iter().find(|(child, _)| *child == at) else {
                break;
            };
            if let Some((_, name, _, _)) = rows.iter().find(|(_, _, _, id)| id == parent) {
                out.insert(0, name.clone());
            }
            at = parent.clone();
        }
        out
    };
    rows.iter()
        .filter(|(kind, ..)| kind != FOLDER_TYPE)
        .map(|(_, name, path, id)| Listed {
            name: name.clone(),
            path: under(dir, path),
            folders: folders_of(id),
        })
        .collect()
}

/// The projects of a `.slnx`'s text, the solution being in `dir`.
pub fn slnx(text: &str, dir: &Path) -> Vec<Listed> {
    let mut out = Vec::new();
    let mut folders: Vec<Vec<String>> = Vec::new();
    for token in tokens(text.trim_start_matches('\u{feff}')) {
        match &token {
            Token::Start { name, empty, .. } if name == "Folder" => {
                let parts: Vec<String> = token
                    .attr("Name")
                    .unwrap_or("")
                    .split('/')
                    .filter(|p| !p.is_empty())
                    .map(str::to_string)
                    .collect();
                if !empty {
                    folders.push(parts);
                }
            }
            Token::End { name } if name == "Folder" => {
                folders.pop();
            }
            Token::Start { name, .. } if name == "Project" => {
                let Some(path) = token.attr("Path").filter(|p| !p.is_empty()) else {
                    continue;
                };
                let path = under(dir, path);
                out.push(Listed {
                    name: stem(&path),
                    path,
                    folders: folders.last().cloned().unwrap_or_default(),
                });
            }
            _ => {}
        }
    }
    out
}

/// The solution a `.slnf` filters and the projects it lists (as written,
/// relative to that solution), the filter being in `dir`.
pub fn slnf(text: &str, dir: &Path) -> Option<(PathBuf, Vec<String>)> {
    let json: serde_json::Value = serde_json::from_str(text.trim_start_matches('\u{feff}')).ok()?;
    let solution = json.get("solution")?;
    let path = under(dir, solution.get("path")?.as_str()?);
    let projects = solution
        .get("projects")
        .and_then(|p| p.as_array())
        .into_iter()
        .flatten()
        .filter_map(|p| p.as_str().map(str::to_string))
        .collect();
    Some((path, projects))
}

/// The projects the solution file at `path` lists, read from the disk;
/// the error says what could not be read. A filter's are those of its
/// solution that it lists.
pub fn projects(path: &Path) -> Result<Vec<Listed>, String> {
    let read = |p: &Path| {
        std::fs::read_to_string(p).map_err(|e| {
            let name = p.file_name().unwrap_or_default().to_string_lossy();
            format!("{name}: {e}")
        })
    };
    let dir = path.parent().unwrap_or(Path::new(""));
    let extension = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    match extension.as_str() {
        "slnx" => Ok(slnx(&read(path)?, dir)),
        "slnf" => {
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            let (solution, listed) = slnf(&read(path)?, dir)
                .ok_or_else(|| format!("{name}: no solution named in it"))?;
            if solution.extension().and_then(|e| e.to_str()) == Some("slnf") {
                return Err(format!("{name}: a filter of a filter"));
            }
            let inside = solution.parent().unwrap_or(Path::new(""));
            let kept: Vec<PathBuf> = listed.iter().map(|p| under(inside, p)).collect();
            Ok(projects(&solution)?
                .into_iter()
                .filter(|p| kept.contains(&p.path))
                .collect())
        }
        _ => Ok(sln(&read(path)?, dir)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// As `dotnet new sln --format sln` and `dotnet sln add` wrote it
    /// (SDK 10.0.404), its configurations cut.
    const SLN: &str = "\u{feff}\r\nMicrosoft Visual Studio Solution File, Format Version 12.00\r\n# Visual Studio Version 17\r\nProject(\"{2150E333-8FDC-42A3-9474-1A3956D46DE8}\") = \"src\", \"src\", \"{827E0CD3-B72D-47B6-A68D-7590B98EB39B}\"\r\nEndProject\r\nProject(\"{FAE04EC0-301F-11D3-BF4B-00C04F79EFBC}\") = \"App\", \"src\\App\\App.csproj\", \"{0600F2A4-EF21-47E8-98DF-3817E57F211B}\"\r\nEndProject\r\nProject(\"{2150E333-8FDC-42A3-9474-1A3956D46DE8}\") = \"tests\", \"tests\", \"{0AB3BF05-4346-4AA6-1389-037BE0695223}\"\r\nEndProject\r\nProject(\"{FAE04EC0-301F-11D3-BF4B-00C04F79EFBC}\") = \"Lib.Tests\", \"tests\\Lib.Tests\\Lib.Tests.csproj\", \"{60567220-48C4-436A-A454-C2301CCE5B15}\"\r\nEndProject\r\nProject(\"{F2A71F9B-5D33-465A-A702-920D77279786}\") = \"FLib\", \"..\\other\\FLib.fsproj\", \"{6C8981A6-B127-4284-80AC-0CF1983712DC}\"\r\nEndProject\r\nGlobal\r\n\tGlobalSection(SolutionProperties) = preSolution\r\n\t\tHideSolutionNode = FALSE\r\n\tEndGlobalSection\r\n\tGlobalSection(NestedProjects) = preSolution\r\n\t\t{0600F2A4-EF21-47E8-98DF-3817E57F211B} = {827E0CD3-B72D-47B6-A68D-7590B98EB39B}\r\n\t\t{60567220-48C4-436A-A454-C2301CCE5B15} = {0AB3BF05-4346-4AA6-1389-037BE0695223}\r\n\tEndGlobalSection\r\nEndGlobal\r\n";

    #[test]
    fn a_text_solutions_projects_and_their_folders() {
        let found = sln(SLN, Path::new("/w/demo"));
        let rows: Vec<(&str, &Path, Vec<&str>)> = found
            .iter()
            .map(|p| {
                (
                    p.name.as_str(),
                    p.path.as_path(),
                    p.folders.iter().map(String::as_str).collect(),
                )
            })
            .collect();
        assert_eq!(
            rows,
            [
                ("App", Path::new("/w/demo/src/App/App.csproj"), vec!["src"]),
                (
                    "Lib.Tests",
                    Path::new("/w/demo/tests/Lib.Tests/Lib.Tests.csproj"),
                    vec!["tests"]
                ),
                ("FLib", Path::new("/w/other/FLib.fsproj"), vec![]),
            ]
        );
        assert!(sln("", Path::new("/w")).is_empty());
        assert!(sln("Project(\"{X}\") = \"half", Path::new("/w")).is_empty());
    }

    #[test]
    fn an_xml_solutions_projects_and_their_folders() {
        let text = r#"<Solution>
  <Folder Name="/src/">
    <Project Path="src/App/App.csproj" />
    <Project Path="src\FLib\FLib.fsproj" Id="6c8981a6" />
  </Folder>
  <Folder Name="/tests/unit/">
    <Project Path="tests/Lib.Tests/Lib.Tests.csproj" />
  </Folder>
  <Folder Name="/Solution Items/"><File Path="README.md" /></Folder>
  <Project Path="tools/Gen/Gen.csproj"><BuildType Project="Debug" /></Project>
  <Project />
</Solution>"#;
        let found = slnx(text, Path::new("/w"));
        let rows: Vec<(&str, &Path, Vec<&str>)> = found
            .iter()
            .map(|p| {
                (
                    p.name.as_str(),
                    p.path.as_path(),
                    p.folders.iter().map(String::as_str).collect(),
                )
            })
            .collect();
        assert_eq!(
            rows,
            [
                ("App", Path::new("/w/src/App/App.csproj"), vec!["src"]),
                ("FLib", Path::new("/w/src/FLib/FLib.fsproj"), vec!["src"]),
                (
                    "Lib.Tests",
                    Path::new("/w/tests/Lib.Tests/Lib.Tests.csproj"),
                    vec!["tests", "unit"]
                ),
                ("Gen", Path::new("/w/tools/Gen/Gen.csproj"), vec![]),
            ]
        );
    }

    #[test]
    fn a_filter_keeps_the_projects_it_lists() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        std::fs::write(root.join("Demo.sln"), SLN.replace("..\\other", "src\\FLib")).unwrap();
        std::fs::create_dir_all(root.join("filters")).unwrap();
        std::fs::write(
            root.join("filters/App.slnf"),
            r#"{"solution": {"path": "..\\Demo.sln", "projects": ["src\\App\\App.csproj", "gone\\X.csproj"]}}"#,
        )
        .unwrap();
        let all = projects(&root.join("Demo.sln")).unwrap();
        assert_eq!(all.len(), 3);
        let kept = projects(&root.join("filters/App.slnf")).unwrap();
        assert_eq!(kept.len(), 1);
        assert_eq!(kept[0].path, root.join("src/App/App.csproj"));
        assert!(
            is_solution(&root.join("filters/App.SLNF")) && !is_solution(&root.join("a.csproj"))
        );
        let missing = projects(&root.join("None.sln")).unwrap_err();
        assert!(missing.starts_with("None.sln: "), "{missing}");
        std::fs::write(root.join("bad.slnf"), "{}").unwrap();
        assert!(projects(&root.join("bad.slnf")).is_err());
    }

    /// Windows: a solution in a folder with a drive and a space, its paths
    /// in backslashes (as Visual Studio and `dotnet sln add` write them)
    /// or slashes, `..` taken out; the paths are Windows' own, each project
    /// file found on the disk.
    #[cfg(windows)]
    #[test]
    fn windows_solutions_paths_are_the_disks() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("My Demo");
        for p in [r"src\App", r"tests\Lib.Tests", r"other"] {
            std::fs::create_dir_all(root.join(p)).unwrap();
        }
        std::fs::create_dir_all(dir.path().join("other")).unwrap();
        for p in [
            r"My Demo\src\App\App.csproj",
            r"My Demo\tests\Lib.Tests\Lib.Tests.csproj",
            r"other\FLib.fsproj",
        ] {
            std::fs::write(dir.path().join(p), "<Project />").unwrap();
        }
        std::fs::write(root.join("Demo.sln"), SLN).unwrap();
        std::fs::write(
            root.join("Demo.slnx"),
            "<Solution><Folder Name=\"/src/\"><Project Path=\"src\\App\\App.csproj\" /></Folder><Project Path=\"tests/Lib.Tests/Lib.Tests.csproj\" /></Solution>",
        )
        .unwrap();
        let sln = projects(&root.join("Demo.sln")).unwrap();
        let slnx = projects(&root.join("Demo.slnx")).unwrap();
        let app = format!(r"{}\src\App\App.csproj", root.display());
        let tests = format!(r"{}\tests\Lib.Tests\Lib.Tests.csproj", root.display());
        let flib = format!(r"{}\other\FLib.fsproj", dir.path().display());
        let names = |l: &[Listed]| {
            l.iter()
                .map(|p| p.path.display().to_string())
                .collect::<Vec<_>>()
        };
        assert_eq!(names(&sln), [app.clone(), tests.clone(), flib]);
        assert_eq!(names(&slnx), [app, tests]);
        assert!(sln.iter().chain(&slnx).all(|p| p.path.is_file()));
    }
}
