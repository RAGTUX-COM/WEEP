//! Coverage for the common Coverage tool (`weep_cargo::build::Coverer`):
//! `dotnet test` under coverlet's collector, its Cobertura report read as
//! per-line hits.
//!
//! The line: `dotnet test [<path>] --no-restore [--filter <f>]
//! --collect:"XPlat Code Coverage" --results-directory <scratch>`
//! (coverlet.collector 6.0.4 on SDK 10.0.404, seen: one
//! `<guid>/coverage.cobertura.xml` per test project). The collector is a
//! package of the test project (`coverlet.collector`, which the SDK's
//! xUnit, NUnit and MSTest templates reference); a project without it
//! runs its tests and measures nothing, which is said with the line that
//! adds it. Nothing is restored: a project not restored is said as every
//! .NET run's is.
//!
//! The report, as coverlet writes it: `<sources><source>/</source>`, then
//! `<class filename="w/src/Lib/Class1.cs">` with its lines twice, under
//! each `<method>` and again under the class; the class's own are read.
//! `<line number="9" hits="1" branch="True" condition-coverage="50%
//! (1/2)">`: a line run whose branches were not all taken is partial.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use weep_cargo::build::{Coverage, Coverer, FileHits, LineHits};
use weep_cargo::command::{CargoCommand, Processes, Show};
use weep_run::testing::cc::xml::{tokens, Token};

/// The collector's name on `dotnet test`'s line.
const COLLECTOR: &str = "XPlat Code Coverage";

/// How the .NET build tool runs tests under coverage: a
/// `dotnet-test-experimental` row's path and filter, else the folder's
/// tests.
pub const COVERER: Coverer = Coverer {
    args: row_args,
    all: ("all the solution's tests", &[]),
    run: cover,
};

/// The arguments of a test row for [`cover`]: its `path` as written, and
/// its filter as the Tests tool's run has it. `None` for a row of another
/// type, or one whose filter cannot be written.
fn row_args(row: &serde_json::Value) -> Option<Vec<String>> {
    let config: weep_run::RunConfig = serde_json::from_value(row.clone()).ok()?;
    if config.kind != weep_run::dotnet::TEST {
        return None;
    }
    let same = |s: &str| s.to_string();
    let mut args = Vec::new();
    if let Some(path) = row.get("path").and_then(|p| p.as_str()).map(str::trim) {
        if !path.is_empty() {
            args.push(path.to_string());
        }
    }
    if let Some(filter) = weep_run::dotnet::test_filter(&config, &same).ok()? {
        args.extend(["--filter".into(), filter]);
    }
    Some(args)
}

/// A Cobertura report's lines per file: 0-based line, hits, partial.
pub fn parse_cobertura(text: &str) -> Vec<FileHits> {
    let mut sources: Vec<String> = Vec::new();
    let mut files: BTreeMap<PathBuf, BTreeMap<usize, (u64, bool)>> = BTreeMap::new();
    let mut in_source = false;
    let mut class: Option<String> = None;
    let mut methods = 0usize;
    for token in tokens(text.trim_start_matches('\u{feff}')) {
        match &token {
            Token::Start { name, empty, .. } => match name.as_str() {
                "source" => in_source = !empty,
                "class" => class = token.attr("filename").map(str::to_string),
                "methods" if !empty => methods += 1,
                "line" if methods == 0 => {
                    let (Some(file), Some(number)) = (
                        &class,
                        token.attr("number").and_then(|n| n.parse::<usize>().ok()),
                    ) else {
                        continue;
                    };
                    if number == 0 {
                        continue;
                    }
                    let hits = token
                        .attr("hits")
                        .and_then(|h| h.parse::<u64>().ok())
                        .unwrap_or(0);
                    let partial = hits > 0
                        && token
                            .attr("branch")
                            .is_some_and(|b| b.eq_ignore_ascii_case("true"))
                        && token
                            .attr("condition-coverage")
                            .is_some_and(|c| !c.trim_start().starts_with("100%"));
                    let path = source_path(&sources, file);
                    let line = files
                        .entry(path)
                        .or_default()
                        .entry(number - 1)
                        .or_default();
                    // A file in two classes (or two reports): a line is
                    // run when any ran it, partial unless one ran it whole.
                    let was_whole = line.0 > 0 && !line.1;
                    line.0 = line.0.saturating_add(hits);
                    line.1 = line.0 > 0 && !was_whole && (partial || (hits == 0 && line.1));
                }
                _ => {}
            },
            Token::Text(t) if in_source => {
                sources.push(t.trim().to_string());
                in_source = false;
            }
            Token::End { name } => match name.as_str() {
                "source" => in_source = false,
                "class" => class = None,
                "methods" => methods = methods.saturating_sub(1),
                _ => {}
            },
            _ => {}
        }
    }
    files
        .into_iter()
        .map(|(path, lines)| FileHits {
            path,
            lines: lines
                .into_iter()
                .map(|(line, (hits, partial))| LineHits {
                    line,
                    hits,
                    partial,
                })
                .collect(),
        })
        .collect()
}

/// A class's file against the report's sources: the first under which it
/// is there, else under the first.
fn source_path(sources: &[String], file: &str) -> PathBuf {
    if Path::new(file).is_absolute() || sources.is_empty() {
        return PathBuf::from(file);
    }
    let all: Vec<PathBuf> = sources.iter().map(|s| Path::new(s).join(file)).collect();
    all.iter()
        .find(|p| p.is_file())
        .unwrap_or(&all[0])
        .to_path_buf()
}

fn scratch() -> PathBuf {
    use std::sync::atomic::{AtomicUsize, Ordering};
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    std::env::temp_dir().join(format!(
        "weep-dotnet-cover-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ))
}

fn reports(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = entry.path();
        if path.is_dir() {
            reports(&path, out);
        } else if path.extension().is_some_and(|e| e == "xml") {
            out.push(path);
        }
    }
}

/// The last lines of what a run said that are not blank.
fn last_words(said: &str) -> String {
    let lines: Vec<&str> = said.lines().filter(|l| !l.trim().is_empty()).collect();
    lines[lines.len().saturating_sub(8)..].join("\n")
}

/// What is tested: the first argument where it is no option, a relative
/// one against `root` or, as a row writes it against the workspace's
/// root, against the nearest folder above where it is there.
fn target(root: &Path, args: &[String]) -> Option<PathBuf> {
    let first = args.first().filter(|a| !a.starts_with('-'))?;
    let written = Path::new(first);
    if written.is_absolute() {
        return Some(written.to_path_buf());
    }
    root.ancestors()
        .map(|dir| dir.join(written))
        .find(|p| p.exists())
        .or_else(|| Some(root.join(written)))
}

/// The folder's one thing to test where the arguments name none: its
/// only solution, else its only project file; `None` leaves it to
/// `dotnet test`, which says what it found.
fn only_target(root: &Path) -> Option<PathBuf> {
    let files: Vec<PathBuf> = std::fs::read_dir(root)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .collect();
    let solutions: Vec<&PathBuf> = files
        .iter()
        .filter(|p| p.extension().is_some_and(|e| e == "sln" || e == "slnx"))
        .collect();
    match solutions.as_slice() {
        [one] => Some((*one).clone()),
        [] => {
            let projects: Vec<&PathBuf> = files
                .iter()
                .filter(|p| crate::project::is_project_file(p))
                .collect();
            match projects.as_slice() {
                [one] => Some((*one).clone()),
                _ => None,
            }
        }
        _ => None,
    }
}

/// Runs `dotnet test` under coverlet's collector in `root` with `args`
/// and reads its reports. Blocking. The tests failing still gives the
/// lines that ran.
pub fn cover(
    root: &Path,
    _output: Option<&Path>,
    args: &[String],
    processes: &dyn Processes,
) -> Result<Coverage, String> {
    let results = scratch();
    let named = target(root, args);
    let rest = if named.is_some() { &args[1..] } else { args };
    let tested = named.or_else(|| only_target(root));
    let mut line: Vec<String> = vec!["test".into()];
    line.extend(tested.as_ref().map(|p| p.display().to_string()));
    line.push("--no-restore".into());
    line.extend(rest.iter().cloned());
    line.push(format!("--collect:{COLLECTOR}"));
    line.push("--results-directory".into());
    line.push(results.display().to_string());
    line.extend(["--nologo".to_string(), "-tl:off".to_string()]);
    // The workspace's chosen SDK, under WEEP's .NET environment, the
    // resolver's switch included: as every .NET run.
    let command = CargoCommand {
        program: weep_run::dotnet::PROGRAM.into(),
        args: line.clone(),
        cwd: root.to_path_buf(),
        env: weep_run::dotnet::line_environment(&line, root),
    };
    let output = match processes.run(&command, Show::All) {
        Ok(output) => output,
        Err(e) => {
            let _ = std::fs::remove_dir_all(&results);
            return Err(e);
        }
    };
    let said = format!("{}{}", output.stdout, output.stderr);
    let mut found = Vec::new();
    reports(&results, &mut found);
    found.sort();
    let mut files: BTreeMap<PathBuf, BTreeMap<usize, (u64, bool)>> = BTreeMap::new();
    for report in &found {
        let Ok(text) = std::fs::read_to_string(report) else {
            continue;
        };
        for file in parse_cobertura(&text) {
            let lines = files.entry(file.path).or_default();
            for l in file.lines {
                let line = lines.entry(l.line).or_insert((0, false));
                let was_whole = line.0 > 0 && !line.1;
                line.0 = line.0.saturating_add(l.hits);
                line.1 = line.0 > 0 && !was_whole && (l.partial || (l.hits == 0 && line.1));
            }
        }
    }
    let _ = std::fs::remove_dir_all(&results);
    if found.is_empty() {
        if let Some(words) = said
            .lines()
            .find_map(|l| weep_run::dotnet::restore_words(l, &line))
        {
            return Err(words);
        }
        if said.contains("Unable to find a datacollector") || output.success {
            let project = tested
                .as_ref()
                .map(|p| p.display().to_string())
                .unwrap_or_else(|| "<test project>".into());
            return Err(format!(
                "The tests ran without coverlet's collector, so nothing was measured. \
                 Add it to the test project: dotnet add {project} package coverlet.collector"
            ));
        }
        return Err(format!(
            "dotnet test measured nothing:\n{}",
            last_words(&said)
        ));
    }
    Ok(Coverage {
        files: files
            .into_iter()
            .map(|(path, lines)| FileHits {
                path,
                lines: lines
                    .into_iter()
                    .map(|(line, (hits, partial))| LineHits {
                        line,
                        hits,
                        partial,
                    })
                    .collect(),
            })
            .collect(),
        through: "dotnet test (coverlet)".into(),
        tests_failed: (!output.success).then(|| {
            said.lines()
                .rev()
                .find(|l| l.trim_start().starts_with("Failed!"))
                .map(|l| l.trim().to_string())
                .unwrap_or_else(|| last_words(&said))
        }),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// coverlet.collector 6.0.4's report of the fixture, cut.
    const REPORT: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<coverage line-rate="0.4615" branch-rate="0.25" version="1.9" timestamp="1797953166" lines-covered="6" lines-valid="13" branches-covered="1" branches-valid="4">
  <sources>
    <source>/</source>
  </sources>
  <packages>
    <package name="Lib" line-rate="0.4615" branch-rate="0.25" complexity="6">
      <classes>
        <class name="Lib.Calc" filename="w/demo/src/Lib/Class1.cs" line-rate="0.4615" branch-rate="0.25" complexity="6">
          <methods>
            <method name="Add" signature="(System.Int32,System.Int32)" line-rate="1" branch-rate="1" complexity="1">
              <lines>
                <line number="5" hits="1" branch="False" />
              </lines>
            </method>
            <method name="Sign" signature="(System.Int32)" line-rate="0.5555" branch-rate="0.25" complexity="4">
              <lines>
                <line number="9" hits="1" branch="True" condition-coverage="50% (1/2)">
                  <conditions>
                    <condition number="7" type="jump" coverage="50%" />
                  </conditions>
                </line>
                <line number="13" hits="0" branch="True" condition-coverage="0% (0/2)" />
              </lines>
            </method>
          </methods>
          <lines>
            <line number="5" hits="1" branch="False" />
            <line number="9" hits="1" branch="True" condition-coverage="50% (1/2)">
              <conditions>
                <condition number="7" type="jump" coverage="50%" />
              </conditions>
            </line>
            <line number="13" hits="0" branch="True" condition-coverage="0% (0/2)" />
            <line number="18" hits="3" branch="True" condition-coverage="100% (2/2)" />
          </lines>
        </class>
        <class name="Lib.Calc/Nested" filename="w/demo/src/Lib/Class1.cs">
          <methods />
          <lines>
            <line number="30" hits="2" branch="False" />
          </lines>
        </class>
      </classes>
    </package>
  </packages>
</coverage>"#;

    #[test]
    fn a_cobertura_reports_lines() {
        let files = parse_cobertura(REPORT);
        assert_eq!(files.len(), 1);
        assert_eq!(files[0].path, Path::new("/w/demo/src/Lib/Class1.cs"));
        let rows: Vec<(usize, u64, bool)> = files[0]
            .lines
            .iter()
            .map(|l| (l.line, l.hits, l.partial))
            .collect();
        // Each line once (the methods' copies not counted), 0-based.
        assert_eq!(
            rows,
            [
                (4, 1, false),
                (8, 1, true),
                (12, 0, false),
                (17, 3, false),
                (29, 2, false)
            ]
        );
        assert!(parse_cobertura("").is_empty());
        assert!(parse_cobertura("<coverage><packages /></coverage>").is_empty());
    }

    #[test]
    fn a_test_rows_arguments() {
        let args = (COVERER.args)(&json!({
            "type": "dotnet-test-experimental", "name": "t",
            "path": "tests/Lib.Tests/Lib.Tests.csproj", "testId": "Lib.Tests.CalcTests.Adds"
        }))
        .unwrap();
        assert_eq!(
            args,
            [
                "tests/Lib.Tests/Lib.Tests.csproj",
                "--filter",
                "FullyQualifiedName=Lib.Tests.CalcTests.Adds"
            ]
        );
        assert_eq!(
            (COVERER.args)(&json!({"type": "dotnet-test-experimental", "name": "t"})),
            Some(vec![])
        );
        assert_eq!(
            (COVERER.args)(&json!({"type": "dotnet", "name": "t"})),
            None
        );
        assert!(COVERER.all.1.is_empty());
    }

    #[test]
    fn what_is_tested() {
        let dir = tempfile::tempdir().unwrap();
        let ws = dir.path();
        std::fs::create_dir_all(ws.join("app/tests")).unwrap();
        std::fs::write(ws.join("app/tests/T.csproj"), "<Project />").unwrap();
        std::fs::write(ws.join("app/App.sln"), "").unwrap();
        let args = |w: &[&str]| w.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        // A row's path is against the workspace's root, above the project's.
        assert_eq!(
            target(&ws.join("app"), &args(&["app/tests/T.csproj"])),
            Some(ws.join("app/tests/T.csproj"))
        );
        assert_eq!(
            target(&ws.join("app"), &args(&["tests/T.csproj", "--filter", "x"])),
            Some(ws.join("app/tests/T.csproj"))
        );
        assert_eq!(target(&ws.join("app"), &args(&["--filter", "x"])), None);
        assert_eq!(only_target(&ws.join("app")), Some(ws.join("app/App.sln")));
        assert_eq!(
            only_target(&ws.join("app/tests")),
            Some(ws.join("app/tests/T.csproj"))
        );
        std::fs::write(ws.join("app/Other.slnx"), "").unwrap();
        assert_eq!(only_target(&ws.join("app")), None);
    }
}
