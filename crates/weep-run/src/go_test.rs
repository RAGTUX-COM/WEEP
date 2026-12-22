//! The Go pack's rung 3 (`docs/go.md`, "Rung 3: tests"): Fleet's `go-test`
//! rows as `go test` command lines, the modules and packages a folder's
//! files make, the `-run` pattern of chosen tests, and the test rows
//! offered per module and per package. The runner that reads a run is
//! [`crate::testing::go`].
//!
//! Fleet's `go-test` type (`documentation.yaml`, the plugin
//! `fleet.plugins.go.frontend`) has `buildParams` ("Build flags and a
//! file, a directory, or a list of packages to build"), `goExecPath`
//! ("Path to go executable"), `testRunParams` ("Parameters to pass to
//! tests") and `testRunPattern` ("Pattern specifying which tests to run
//! (the -run flag of the go test command)"), beside the fields every row
//! has (`workingDir`, `environment`, `environmentFile`).
//!
//! A row starts the bare `go` ([`crate::go::PROGRAM`]), which the
//! toolchain's resolver (`weep_toolchain::resolve`, every `Run`'s) makes
//! the workspace's chosen Go SDK; `goExecPath` names another.

use crate::config::RunConfig;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

/// Fleet's `go-test` type.
pub const TEST: &str = "go-test";

/// Whether rows of this run.json type are made into commands here.
pub fn is_row(kind: &str) -> bool {
    kind == TEST
}

/// What a `go-test` row runs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    pub program: String,
    pub args: Vec<String>,
}

fn text(row: &RunConfig, key: &str, x: &dyn Fn(&str) -> String) -> Option<String> {
    row.rest
        .get(key)
        .and_then(Value::as_str)
        .map(|s| x(s.trim()))
        .filter(|s| !s.is_empty())
}

/// The command line of a `go-test` row: `go test <buildParams> [-run
/// <testRunPattern>] [<testRunParams>]`, `buildParams` split as a shell
/// would (a string; an array is taken as its words) and `./...` where it
/// is empty, `testRunParams` the same, after the packages: `go test`
/// takes its own test flags there (`-count=1`, `-v`, `-bench`) and hands
/// the test binary the rest. The Tests tool adds `-json` when it runs it
/// ([`crate::testing::go`]). Run in `workingDir`, else the workspace's
/// root.
pub fn test_line(row: &RunConfig, x: &dyn Fn(&str) -> String) -> Line {
    let program = text(row, "goExecPath", x).unwrap_or_else(|| crate::go::PROGRAM.to_string());
    let mut args = vec!["test".to_string()];
    let build = crate::node::words(row, "buildParams", x);
    if build.is_empty() {
        args.push("./...".into());
    } else {
        args.extend(build);
    }
    if let Some(pattern) = text(row, "testRunPattern", x) {
        args.extend(["-run".to_string(), pattern]);
    }
    args.extend(crate::node::words(row, "testRunParams", x));
    Line { program, args }
}

// ---- modules and packages ----------------------------------------------------------

/// A module: its path (`go.mod`'s `module` line) and its folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Module {
    pub path: String,
    pub dir: PathBuf,
}

/// A directive's value in a `go.mod` or `go.work` line: the word after
/// it, unquoted, without a comment.
fn directive<'a>(line: &'a str, name: &str) -> Option<&'a str> {
    let line = line.split("//").next()?.trim();
    let rest = line.strip_prefix(name)?;
    if !rest.starts_with([' ', '\t']) {
        return None;
    }
    let value = rest.trim();
    Some(
        value
            .strip_prefix('"')
            .and_then(|v| v.strip_suffix('"'))
            .or_else(|| value.strip_prefix('`').and_then(|v| v.strip_suffix('`')))
            .unwrap_or(value),
    )
}

/// The module path a `go.mod`'s text declares.
pub fn module_path(text: &str) -> Option<String> {
    text.lines()
        .find_map(|l| directive(l, "module"))
        .filter(|p| !p.is_empty())
        .map(str::to_string)
}

/// The folders a `go.work`'s `use` lines name (one line, or a block), as
/// written.
pub fn work_uses(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut block = false;
    for line in text.lines() {
        let bare = line.split("//").next().unwrap_or("").trim();
        if block {
            if bare == ")" {
                block = false;
            } else if !bare.is_empty() {
                out.push(bare.trim_matches('"').to_string());
            }
            continue;
        }
        if let Some(value) = directive(line, "use") {
            if value == "(" {
                block = true;
            } else {
                out.push(value.to_string());
            }
        }
    }
    out
}

/// The module whose `go.mod` is in `dir`.
pub fn module_at(dir: &Path) -> Option<Module> {
    let text = std::fs::read_to_string(dir.join("go.mod")).ok()?;
    Some(Module {
        path: module_path(&text)?,
        dir: dir.to_path_buf(),
    })
}

/// The module a folder is in: the nearest `go.mod` from `dir` up.
pub fn module_of(dir: &Path) -> Option<Module> {
    dir.ancestors().find_map(module_at)
}

/// The modules a `go` command run in `dir` knows: the nearest `go.work`'s
/// (from `dir` up) where there is one, else the module `dir` is in.
/// Read from the files alone.
pub fn modules_of(dir: &Path) -> Vec<Module> {
    let work = dir
        .ancestors()
        .map(|d| d.join("go.work"))
        .find(|f| f.is_file());
    if let Some(work) = work {
        let base = work.parent().unwrap_or(dir);
        if let Ok(text) = std::fs::read_to_string(&work) {
            let modules: Vec<Module> = work_uses(&text)
                .iter()
                .filter_map(|u| module_at(&base.join(u)))
                .collect();
            if !modules.is_empty() {
                return modules;
            }
        }
    }
    module_of(dir).into_iter().collect()
}

/// The folder of the package `import_path`, by the module whose path is
/// its longest prefix; `None` for a package of no module here (the
/// standard library's, a dependency's).
pub fn package_dir(modules: &[Module], import_path: &str) -> Option<PathBuf> {
    modules
        .iter()
        .filter_map(|m| {
            if import_path == m.path {
                return Some((m.path.len(), m.dir.clone()));
            }
            let rest = import_path.strip_prefix(&m.path)?.strip_prefix('/')?;
            Some((m.path.len(), m.dir.join(rest)))
        })
        .max_by_key(|(len, _)| *len)
        .map(|(_, dir)| dir)
}

// ---- the -run pattern ----------------------------------------------------------------

/// A text as a regular expression of Go's `regexp` that matches it alone
/// (`regexp.QuoteMeta`'s set).
pub fn quote_meta(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        if "\\.+*?()|[]{}^$".contains(c) {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

/// The `-run` pattern of one test by its full name (`TestArea/zero/edge`):
/// each level anchored and quoted, `^TestArea$/^zero$/^edge$` (`go test`
/// splits a pattern at each `/` outside brackets and matches a level each;
/// a subtest's name holding a `/` is two levels to it as well).
pub fn test_pattern(name: &str) -> String {
    name.split('/')
        .map(|part| format!("^{}$", quote_meta(part)))
        .collect::<Vec<_>>()
        .join("/")
}

/// The `-run` pattern of several tests: each one's, joined by `|` (`go
/// test` splits at a top-level `|` first, then each side at its `/`s).
pub fn run_pattern(names: &[&str]) -> String {
    let mut seen: Vec<&str> = Vec::new();
    for name in names {
        if !seen.contains(name) {
            seen.push(name);
        }
    }
    seen.iter()
        .map(|n| test_pattern(n))
        .collect::<Vec<_>>()
        .join("|")
}

/// A subtest's name as `go test` reports it: `t.Run`'s text with each
/// blank made `_` (the `testing` package's `rewrite`; an unprintable char
/// it writes as an escape is left as it is here).
pub fn reported_name(text: &str) -> String {
    text.chars()
        .map(|c| if c.is_whitespace() { '_' } else { c })
        .collect()
}

// ---- rows ----------------------------------------------------------------------------

/// `path` against `root` with `/`, `.` for the root itself.
pub fn relative(path: &Path, root: &Path) -> String {
    match path.strip_prefix(root) {
        Ok(rest) if rest.as_os_str().is_empty() => ".".into(),
        Ok(rest) => rest
            .components()
            .map(|c| c.as_os_str().to_string_lossy().into_owned())
            .collect::<Vec<_>>()
            .join("/"),
        Err(_) => path.display().to_string(),
    }
}

/// A package's argument from its module's folder: `./geo`, `.` for the
/// module's own folder.
pub fn package_arg(package: &Path, module: &Path) -> String {
    match relative(package, module).as_str() {
        "." => ".".into(),
        rest => format!("./{rest}"),
    }
}

/// A `go-test` row: `buildParams` in the module's folder (its
/// `workingDir` against the workspace's root, none for the root itself),
/// with a `-run` pattern and the test flags where given.
pub fn test_row(
    name: &str,
    module: &Path,
    root: &Path,
    build: &str,
    pattern: Option<&str>,
    params: Option<&str>,
) -> Value {
    let mut row = json!({ "type": TEST, "name": name, "buildParams": build });
    let dir = relative(module, root);
    if dir != "." {
        row["workingDir"] = dir.into();
    }
    if let Some(pattern) = pattern {
        row["testRunPattern"] = pattern.into();
    }
    if let Some(params) = params {
        row["testRunParams"] = params.into();
    }
    row
}

/// Whether a folder of the workspace is one `go` leaves out of `./...`:
/// `vendor`, `testdata`, a name starting with `.` or `_`.
fn ignored(rel: &Path) -> bool {
    rel.components().any(|c| {
        let name = c.as_os_str().to_string_lossy();
        name == "vendor" || name == "testdata" || name.starts_with('.') || name.starts_with('_')
    })
}

/// The test rows offered for a workspace's Go modules (GoLand makes a
/// configuration per directory or package on a click; WEEP offers them
/// beside run.json's, as the C# pack offers a row per test project): one
/// per module (`./...`, "All tests in <module>") that has a test file, and
/// one per package with test files where a module has more than one, by
/// the package's import path. From the file names alone (`entries`,
/// relative to `root`) and each module's `go.mod`: nothing started, no
/// `go list`. A row `existing` already has by name, or a `go-test` row of
/// the same folder and packages, is not offered again. Nothing is written
/// until the user edits one.
pub fn offered_test_rows(root: &Path, entries: &[&str], existing: &[RunConfig]) -> Vec<RunConfig> {
    let mut modules: Vec<Module> = entries
        .iter()
        .map(Path::new)
        .filter(|p| p.file_name().is_some_and(|n| n == "go.mod"))
        .filter(|p| !ignored(p.parent().unwrap_or(Path::new(""))))
        .filter_map(|p| module_at(&root.join(p.parent().unwrap_or(Path::new("")))))
        .collect();
    modules.sort_by(|a, b| a.dir.cmp(&b.dir));
    // Each test file's folder, in the innermost module holding it.
    let mut packages: Vec<Vec<PathBuf>> = vec![Vec::new(); modules.len()];
    for entry in entries {
        let path = Path::new(entry);
        let is_test = path
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n.ends_with("_test.go"));
        let Some(folder) = path.parent().filter(|_| is_test) else {
            continue;
        };
        let dir = root.join(folder);
        let owner = modules
            .iter()
            .enumerate()
            .filter(|(_, m)| dir.starts_with(&m.dir))
            .max_by_key(|(_, m)| m.dir.components().count());
        if let Some((ix, module)) = owner {
            let inside = dir.strip_prefix(&module.dir).unwrap_or(Path::new(""));
            if !ignored(inside) && !packages[ix].contains(&dir) {
                packages[ix].push(dir);
            }
        }
    }
    let taken = |name: &str, dir: &Path, build: &str| {
        existing.iter().any(|row| {
            row.name == name
                || (row.kind == TEST
                    && row.working_dir.as_deref().map_or(root.to_path_buf(), |d| {
                        if d.is_empty() {
                            root.to_path_buf()
                        } else {
                            root.join(d)
                        }
                    }) == dir
                    && row
                        .rest
                        .get("buildParams")
                        .and_then(Value::as_str)
                        .unwrap_or("./...")
                        .trim()
                        == build
                    && !row.rest.contains_key("testRunPattern"))
        })
    };
    let mut out = Vec::new();
    for (module, mut dirs) in modules.into_iter().zip(packages) {
        if dirs.is_empty() {
            continue;
        }
        dirs.sort();
        let name = format!("All tests in {}", module.path);
        if !taken(&name, &module.dir, "./...") {
            let row = test_row(&name, &module.dir, root, "./...", None, None);
            out.extend(serde_json::from_value(row).ok());
        }
        if dirs.len() < 2 {
            continue;
        }
        for dir in dirs {
            let arg = package_arg(&dir, &module.dir);
            let import = match arg.as_str() {
                "." => module.path.clone(),
                rest => format!("{}/{}", module.path, &rest[2..]),
            };
            let name = format!("Tests in {import}");
            if !taken(&name, &module.dir, &arg) {
                let row = test_row(&name, &module.dir, root, &arg, None, None);
                out.extend(serde_json::from_value(row).ok());
            }
        }
    }
    out
}

#[cfg(test)]
mod tests;
