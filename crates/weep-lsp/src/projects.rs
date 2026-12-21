//! The projects a server is told to load after the handshake, for one that
//! finds none by itself (the C# and F# pack's rung 1: roslyn-ls'
//! `solution/open` and `project/open`; `weep_lang::OpenProjects`).
//!
//! The plainest rule, until choosing a solution is the build tool's
//! (`docs/csharp.md`, decision 6, rung 5): the workspace's one solution
//! where it has exactly one; else, none or several, every project file in
//! it, so that nothing goes unloaded and nothing is chosen for the user.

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
    if let [solution] = solutions.as_slice() {
        return Some((open.solution_method, json!({ "solution": uri(solution)? })));
    }
    projects.sort();
    let uris: Vec<String> = projects.iter().filter_map(|p| uri(p)).collect();
    (!uris.is_empty()).then(|| (open.projects_method, json!({ "projects": uris })))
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
