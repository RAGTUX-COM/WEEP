//! The projects a server is told to load after the handshake, for one that
//! finds none by itself (the C# and F# pack's rung 1: roslyn-ls'
//! `solution/open` and `project/open`; `weep_lang::OpenProjects`).
//!
//! The rule (`docs/csharp.md`, decision 6): the solution the user chose
//! where it is among the workspace's (rung 5: the build tool's choice, a
//! workspace setting, [`opening_chosen`]); else the workspace's one
//! solution where it has exactly one; else, none or several, every project
//! file in it, so that nothing goes unloaded and nothing is chosen for the
//! user.

use serde_json::{json, Value};
use std::path::{Path, PathBuf};

/// The notification and its parameters that tell a server at `root` what to
/// load, from `files`, the workspace's files (its index: what git ignores
/// is not in it); only those under `root` count. `None` when there is no
/// solution and no project.
pub fn opening(
    open: &weep_lang::OpenProjects,
    root: &Path,
    files: impl IntoIterator<Item = PathBuf>,
) -> Option<(&'static str, Value)> {
    opening_chosen(open, root, files, None)
}

/// [`opening`], with the solution the user chose: `chosen`, where it is
/// one of the solutions under `root`, is the one opened, however many
/// there are.
pub fn opening_chosen(
    open: &weep_lang::OpenProjects,
    root: &Path,
    files: impl IntoIterator<Item = PathBuf>,
    chosen: Option<&Path>,
) -> Option<(&'static str, Value)> {
    let named = |path: &Path, patterns: &[&str]| {
        path.file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| patterns.iter().any(|p| weep_lang::matches_name(p, n)))
    };
    let mut solutions = Vec::new();
    let mut projects = Vec::new();
    for path in files {
        if !path.starts_with(root) || out_of_build(&path, root) {
            continue;
        }
        if named(&path, open.solutions) {
            solutions.push(path);
        } else if named(&path, open.projects) {
            projects.push(path);
        }
    }
    let uri = |p: &Path| crate::uri(p).map(|u| u.as_str().to_string());
    if let Some(solution) = chosen.and_then(|c| solutions.iter().find(|s| s.as_path() == c)) {
        return Some((open.solution_method, json!({ "solution": uri(solution)? })));
    }
    if let [solution] = solutions.as_slice() {
        return Some((open.solution_method, json!({ "solution": uri(solution)? })));
    }
    projects.sort();
    let uris: Vec<String> = projects.iter().filter_map(|p| uri(p)).collect();
    (!uris.is_empty()).then(|| (open.projects_method, json!({ "projects": uris })))
}

/// The project files among `files` that `created` files belong to, each
/// file to the nearest above it below `root`. For a server that watches a
/// project's sources but takes no new one up (roslyn-ls 5.13, told of a
/// created `.cs`, does nothing; 5.8 loads the project again): told that the
/// project changed, it loads it again with the file.
pub fn projects_of_created<'a>(
    open: &weep_lang::OpenProjects,
    root: &Path,
    created: impl IntoIterator<Item = &'a Path>,
    files: impl IntoIterator<Item = PathBuf>,
) -> Vec<PathBuf> {
    let is_project = |path: &Path| {
        path.file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| open.projects.iter().any(|p| weep_lang::matches_name(p, n)))
    };
    let created: Vec<&Path> = created
        .into_iter()
        .filter(|f| f.starts_with(root) && !out_of_build(f, root) && !is_project(f))
        .collect();
    if created.is_empty() {
        return Vec::new();
    }
    let projects: Vec<PathBuf> = files
        .into_iter()
        .filter(|p| p.starts_with(root) && is_project(p) && !out_of_build(p, root))
        .collect();
    let mut found = Vec::new();
    for file in created {
        let mut above = file
            .ancestors()
            .skip(1)
            .take_while(|dir| dir.starts_with(root));
        let Some(dir) = above.find(|dir| projects.iter().any(|p| p.parent() == Some(*dir))) else {
            continue;
        };
        for project in projects.iter().filter(|p| p.parent() == Some(dir)) {
            if !found.contains(project) {
                found.push(project.clone());
            }
        }
    }
    found
}

/// Whether a file lies in a build's output (`bin`, `obj`) below `root`: a
/// copied or generated project there is no project of the workspace's.
fn out_of_build(path: &Path, root: &Path) -> bool {
    path.strip_prefix(root).is_ok_and(|rel| {
        rel.components()
            .any(|c| matches!(c.as_os_str().to_str(), Some("bin" | "obj")))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn open() -> weep_lang::OpenProjects {
        let roslyn = weep_lang::server("roslyn").unwrap();
        roslyn.programs[0].open_projects.clone().unwrap()
    }

    fn files(root: &Path, rel: &[&str]) -> Vec<PathBuf> {
        rel.iter().map(|r| root.join(r)).collect()
    }

    #[test]
    fn a_created_file_belongs_to_the_nearest_project() {
        let root = std::env::temp_dir().join("w");
        let all = [
            "Top.csproj",
            "src/A/A.csproj",
            "src/A/obj/Copy.csproj",
            "src/A/X.cs",
        ];
        let of = |created: &[&str]| -> Vec<PathBuf> {
            let created = files(&root, created);
            let created = created.iter().map(PathBuf::as_path);
            projects_of_created(&open(), &root, created, files(&root, &all))
        };
        assert_eq!(
            of(&["src/A/new/N.cs", "src/A/M.cs"]),
            files(&root, &["src/A/A.csproj"])
        );
        assert_eq!(of(&["src/N.cs"]), files(&root, &["Top.csproj"]));
        // What a build writes, a project itself, a file elsewhere: none.
        let other = std::env::temp_dir().join("else.cs");
        assert!(of(&[
            "src/A/obj/Gen.cs",
            "src/A/A.csproj",
            other.to_str().unwrap()
        ])
        .is_empty());
    }

    #[test]
    fn one_solution_is_opened_as_the_solution() {
        let root = std::env::temp_dir().join("w");
        let (method, params) = opening(
            &open(),
            &root,
            files(&root, &["App.sln", "src/App/App.csproj", "README.md"]),
        )
        .unwrap();
        assert_eq!(method, "solution/open");
        let solution = params["solution"].as_str().unwrap();
        assert!(solution.starts_with("file://") && solution.ends_with("/w/App.sln"));
    }

    /// Windows: the solution's address has the drive (lowercase, as every
    /// URI WEEP writes), forward slashes and a space escaped.
    #[cfg(windows)]
    #[test]
    fn a_windows_solution_is_opened_by_its_file_uri() {
        let root = PathBuf::from(r"C:\My Demo");
        let (method, params) = opening(
            &open(),
            &root,
            files(&root, &["App.sln", r"src\App\App.csproj"]),
        )
        .unwrap();
        assert_eq!(method, "solution/open");
        assert_eq!(params["solution"], "file:///c:/My%20Demo/App.sln");
    }

    #[test]
    fn none_or_several_solutions_open_every_project() {
        let root = std::env::temp_dir().join("w");
        for rel in [
            &["src/B/B.csproj", "src/A/A.csproj"][..],
            &["One.sln", "Two.slnx", "src/B/B.csproj", "src/A/A.csproj"][..],
        ] {
            let (method, params) = opening(&open(), &root, files(&root, rel)).unwrap();
            assert_eq!(method, "project/open");
            let projects: Vec<&str> = params["projects"]
                .as_array()
                .unwrap()
                .iter()
                .map(|p| p.as_str().unwrap())
                .collect();
            assert_eq!(projects.len(), 2, "{projects:?}");
            assert!(projects[0].ends_with("/src/A/A.csproj"), "{projects:?}");
        }
    }

    #[test]
    fn the_chosen_solution_is_opened_among_several() {
        let root = std::env::temp_dir().join("w");
        let all = ["One.sln", "sub/Two.slnx", "src/A/A.csproj"];
        let chosen = root.join("sub/Two.slnx");
        let (method, params) =
            opening_chosen(&open(), &root, files(&root, &all), Some(&chosen)).unwrap();
        assert_eq!(method, "solution/open");
        assert!(params["solution"]
            .as_str()
            .unwrap()
            .ends_with("/w/sub/Two.slnx"));
        // One that is not there chooses nothing.
        let gone = root.join("Gone.sln");
        let (method, _) = opening_chosen(&open(), &root, files(&root, &all), Some(&gone)).unwrap();
        assert_eq!(method, "project/open");
    }

    #[test]
    fn nothing_outside_the_root_or_in_a_build_and_nothing_to_open() {
        let root = std::env::temp_dir().join("w");
        let elsewhere = std::env::temp_dir().join("other").join("X.csproj");
        let found = opening(
            &open(),
            &root,
            files(&root, &["obj/Debug/X.csproj", "bin/Y.csproj", "a.fsproj"])
                .into_iter()
                .chain([elsewhere]),
        );
        assert_eq!(found, None);
    }
}
