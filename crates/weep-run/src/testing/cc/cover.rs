//! Coverage of C and C++ tests for the common Coverage tool
//! (`docs/c-cpp.md`, "Coverage"): the [`Coverer`] of the `cmake` build
//! tool. A `weep.cmake` row of a test binary or a `weep.ctest` row resolves
//! to its launcher's call, [`weep_cmake::cover`] turns that into one of an
//! instrumented build beside the user's, the launcher runs it, and the
//! lines are read once it ends. With no such row, CTest runs everything.

use super::{framework_of_args, CMAKE_TYPE, CTEST_TYPE};
use crate::config::{Command, RunConfig};
use serde_json::Value;
use std::path::Path;
use weep_cargo::build::{Coverage, Coverer};
use weep_cargo::command::{CargoCommand, Processes, Show};
use weep_cmake::call::BUILT;
use weep_cmake::cover::Covering;
use weep_cmake::{Action, Call};

/// How CMake's projects run tests under coverage.
pub const COVERER: Coverer = Coverer {
    args: row_args,
    all: ("all the project's tests", &[]),
    run: cover,
};

/// A row passed on whole, as one argument of JSON: any `weep.ctest` row, a
/// `weep.cmake` row that runs a test binary. Its paths are absolute
/// ([`crate::cmake::rooted`]).
fn row_args(row: &Value) -> Option<Vec<String>> {
    let config: RunConfig = serde_json::from_value(row.clone()).ok()?;
    let tests = match config.kind.as_str() {
        CTEST_TYPE => true,
        CMAKE_TYPE => {
            framework_of_args(&config.args).is_some()
                || config
                    .command(Path::new(""), None)
                    .is_ok_and(|command| super::binary_test(&command).is_some())
        }
        _ => false,
    };
    tests.then(|| vec![row.to_string()])
}

/// The row of every test of the project in `root`.
fn whole_project(root: &Path) -> RunConfig {
    let call = Call::new(Action::Ctest, root.to_path_buf(), root.to_path_buf());
    RunConfig {
        kind: CTEST_TYPE.into(),
        ..super::cmake_row("all the project's tests".into(), &call, Vec::new())
    }
}

/// What a run said that names why, or its last lines, in either case
/// without the launcher's own.
fn words(text: &str) -> String {
    let lines: Vec<&str> = text
        .lines()
        .map(str::trim_end)
        .filter(|l| !l.trim().is_empty() && *l != BUILT)
        .collect();
    let errors: Vec<&str> = lines
        .iter()
        .filter(|l| l.contains("error: ") || l.contains("CMake Error"))
        .take(6)
        .copied()
        .collect();
    if errors.is_empty() {
        lines[lines.len().saturating_sub(12)..].join("\n")
    } else {
        errors.join("\n")
    }
}

/// What a run whose tests failed says of them: CTest's list, GoogleTest's
/// and Catch2's lines of the failed, else its last lines.
fn failed_words(text: &str) -> String {
    let lines: Vec<&str> = text.lines().map(str::trim).collect();
    let of = |at: usize| lines[at..].iter().copied().filter(|l| !l.is_empty());
    if let Some(at) = lines
        .iter()
        .position(|l| l.starts_with("The following tests FAILED:"))
    {
        // Without that heading: the tool says that tests failed.
        let failed: Vec<&str> = of(at + 1)
            .take_while(|l| !l.starts_with("Errors while"))
            .collect();
        return failed.join("\n");
    }
    let failed: Vec<&str> = of(0)
        .filter(|l| l.starts_with("[  FAILED  ]") || l.starts_with("test cases:"))
        .collect();
    if failed.is_empty() {
        return words(text);
    }
    failed.join("\n")
}

/// Runs the row `args` holds (else every test of the project at `root`)
/// under coverage. Blocking.
fn cover(
    root: &Path,
    _output: Option<&Path>,
    args: &[String],
    processes: &dyn Processes,
) -> Result<Coverage, String> {
    let config = match args.first() {
        Some(row) => serde_json::from_str::<RunConfig>(row).map_err(|e| e.to_string())?,
        None => whole_project(root),
    };
    let command = config.command(root, None)?;
    cover_command(&command, processes)
}

/// [`cover`] for a resolved row's command. Its build and its tests are
/// seen as they run and can be stopped; the tools that read the result are
/// short and unseen.
pub(super) fn cover_command(
    command: &Command,
    processes: &dyn Processes,
) -> Result<Coverage, String> {
    let call = Call::parse(&command.args)
        .filter(|c| matches!(c.action, Action::Run | Action::Ctest))
        .ok_or("The row runs no test of a CMake project")?;
    let covering = Covering::new(&call);
    covering.clear();
    let mut process = CargoCommand::from(command);
    process.args = covering.call.to_args();
    let env = covering.env.iter();
    process.env.extend(env.map(|(k, v)| (k.clone(), v.clone())));
    let output = processes.run(&process, Show::Without(BUILT))?;
    let stdout = &output.stdout;
    let said = format!("{stdout}\n{}", output.stderr);
    if !stdout.lines().any(|l| l == BUILT) {
        return Err(covering
            .refusal()
            .unwrap_or_else(|| format!("The instrumented build failed:\n{}", words(&said))));
    }
    if call.action == Action::Ctest && said.contains("No tests were found!!!") {
        return Err(
            "CTest has no such test in this project (enable_testing() and add_test, or \
             gtest_discover_tests, declare them). A test binary's own tests are covered from \
             a test's run icon"
                .into(),
        );
    }
    let failed = (!output.success).then(|| failed_words(&said));
    let measured = covering.read().map_err(|e| match &failed {
        Some(words) => format!("{e}\n{words}"),
        None => e,
    })?;
    Ok(Coverage {
        files: measured.files,
        through: measured.through,
        tests_failed: failed,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn the_rows_that_run_tests_are_covered() {
        let taken = |row: Value| row_args(&row).is_some();
        assert!(taken(json!({"type": "weep.ctest", "name": "t"})));
        assert!(taken(
            json!({"type": "weep.cmake", "name": "t", "file": "/w/t.cpp", "args": ["--gtest_filter=A.b"]})
        ));
        assert!(!taken(
            json!({"type": "command", "name": "t", "program": "x"})
        ));
        // A program, by its source's includes; a test binary by them too.
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        std::fs::write(root.join("CMakeLists.txt"), "project(x)\n").unwrap();
        std::fs::write(root.join("main.cpp"), "#include <vector>\n").unwrap();
        std::fs::write(root.join("t.cpp"), "#include <gtest/gtest.h>\n").unwrap();
        let row = |file: &str| {
            json!({"type": "weep.cmake", "name": "t", "project": root.display().to_string(),
                   "file": root.join(file).display().to_string()})
        };
        assert!(taken(row("t.cpp")));
        assert!(!taken(row("main.cpp")));
        assert_eq!((COVERER.all.1).len(), 0);
        let whole = whole_project(root).command(root, None).unwrap();
        let call = Call::parse(&whole.args).unwrap();
        assert_eq!((call.action, call.source.as_path()), (Action::Ctest, root));
    }

    #[test]
    fn a_failed_run_is_said_in_its_own_words() {
        let ctest = "50% tests passed\n\nThe following tests FAILED:\n\t  2 - unit (Failed)\n\
                     Errors while running CTest\n";
        assert_eq!(failed_words(ctest), "2 - unit (Failed)");
        assert_eq!(
            failed_words("[ RUN      ] A.b\n[  FAILED  ] A.b (0 ms)\nx\n"),
            "[  FAILED  ] A.b (0 ms)"
        );
        assert_eq!(
            words("[1/2] Building\n/w/a.c:2:3: error: 'x' undeclared\nninja: stopped\n"),
            "/w/a.c:2:3: error: 'x' undeclared"
        );
        assert_eq!(words(&format!("a\n{BUILT}\n\nb\n")), "a\nb");
    }

    /// A CTest row covered as the app does it, its output watched: the real
    /// launcher (`cargo test -p weep-cmake` builds it), CMake and GCC or
    /// Clang. Skipped without them.
    #[cfg(unix)]
    #[test]
    fn the_real_run_shows_its_output_and_measures() {
        use crate::watched::{watched, WatchedEvent};
        let exe = std::env::current_exe().unwrap();
        let built = exe.ancestors().map(|d| d.join("weep-cmake-launcher"));
        let launcher = built.into_iter().find(|p| p.is_file());
        let has = |tool: &str| {
            let path = std::env::var_os("PATH").unwrap_or_default();
            let found = std::env::split_paths(&path).any(|d| d.join(tool).is_file());
            found
        };
        let tools = has("cmake") && (has("ninja") || has("make")) && has("c++");
        let Some(launcher) = launcher.filter(|_| tools) else {
            eprintln!("skipped: no weep-cmake-launcher, CMake, Ninja or compiler");
            return;
        };
        let dir = tempfile::tempdir().unwrap();
        let root = &dir.path().canonicalize().unwrap();
        std::fs::write(
            root.join("CMakeLists.txt"),
            "cmake_minimum_required(VERSION 3.20)\nproject(p CXX)\nenable_testing()\n\
             add_executable(t t.cpp)\nadd_test(NAME good COMMAND t)\n\
             add_test(NAME bad COMMAND t x)\n",
        )
        .unwrap();
        let source =
            "int main(int n, char **) {\n  if (n > 5)\n    return 7;\n  return n - 1;\n}\n";
        std::fs::write(root.join("t.cpp"), source).unwrap();
        let mut command = whole_project(root).command(root, None).unwrap();
        command.program = launcher.display().to_string();
        let (watch, worker) = watched(|| {});
        let coverage = cover_command(&command, &worker).unwrap();
        assert!(coverage.tests_failed.unwrap().contains("bad"));
        let file = coverage.files.iter().find(|f| f.path.ends_with("t.cpp"));
        let hits = |line: usize| {
            let lines = &file.unwrap().lines;
            lines.iter().find(|l| l.line == line).map(|l| l.hits)
        };
        assert_eq!((hits(1), hits(2), hits(3)), (Some(2), Some(0), Some(2)));
        let shown: Vec<String> = watch
            .poll()
            .into_iter()
            .filter_map(|e| match e {
                WatchedEvent::Line(l) | WatchedEvent::Stderr(l) => Some(l),
                WatchedEvent::Started(_) => None,
            })
            .collect();
        assert!(
            shown.iter().any(|l| l.contains("tests passed")),
            "{shown:?}"
        );
        assert!(!shown.iter().any(|l| l == BUILT), "{shown:?}");
    }
}
