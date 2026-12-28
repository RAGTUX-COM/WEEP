//! The Java and Kotlin pack's coverage for the common Coverage tool (rung
//! 3, `docs/java.md`, "Rung 3: tests"): JaCoCo, IDEA's own default
//! coverage runner, through each build tool's own way of running it, its
//! XML report read into the tool's neutral shape
//! (`weep_cargo::build::Coverage`), per file and line.
//!
//! Neither way edits the project's build files:
//!
//! - **Gradle** ([`GRADLE_COVERER`]): the test run with WEEP's init script
//!   ([`super::gradle::INIT_SCRIPT`]) and the system property
//!   `weep.jacoco.xml`, which applies Gradle's own `jacoco` plugin to every
//!   project with Java's plugin, runs its `jacocoTestReport` after the
//!   tests and writes its XML report to WEEP's file (one a project, named
//!   by the script's `coverage` lines). The plugin's agent comes from the
//!   project's repositories as any dependency does (Gradle 8.14's JaCoCo
//!   is 0.8.13).
//! - **Maven** ([`MAVEN_COVERER`]): JaCoCo's Maven plugin by its full
//!   name, pinned ([`JACOCO`]): `org.jacoco:jacoco-maven-plugin:0.8.14:
//!   prepare-agent`, the run's phases, then its `report`, with
//!   `-Dmaven.test.failure.ignore=true` so that failed tests still give
//!   their report; each module's `target/site/jacoco/jacoco.xml`.
//!
//! Both are the user's click: they run with the user's own network, as a
//! test run does (decision 10), and write what the build tools write
//! (Gradle's `build/jacoco/test.exec`, Maven's `target/jacoco.exec` and
//! `target/site/jacoco/`).
//!
//! The report (JaCoCo 0.8.13 and 0.8.14 alike):
//!
//! ```text
//! <report name="app">
//!   <package name="demo/app">
//!     <class name="demo/app/App" sourcefilename="App.java">…</class>
//!     <sourcefile name="App.java">
//!       <line nr="7" mi="0" ci="4" mb="0" cb="0"/>
//! ```
//!
//! a line per line of code: its missed and covered instructions and
//! branches. JaCoCo counts no hits: a line that ran is one hit, partial
//! where some of its instructions or branches never ran. A source file is
//! found by its package's folder in the project's source folders.

use super::gradle;
use super::junit;
use crate::config::Command;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};
use weep_cargo::build::{Coverage, Coverer, FileHits, LineHits};
use weep_cargo::command::{CargoCommand, Processes, Show};

/// The JaCoCo Maven plugin a Maven coverage run names.
pub const JACOCO: &str = "org.jacoco:jacoco-maven-plugin:0.8.14";

/// One line of a report's source file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Line {
    pub number: u32,
    pub missed: u32,
    pub covered: u32,
    pub missed_branches: u32,
    pub covered_branches: u32,
}

/// A report's source files, each as `<package>/<file>` with its lines,
/// in order.
pub fn parse_report(text: &str) -> Vec<(String, Vec<Line>)> {
    use super::cc::xml::{tokens, Token};
    let mut out: Vec<(String, Vec<Line>)> = Vec::new();
    let mut package = String::new();
    for token in tokens(text) {
        let Token::Start { name, .. } = &token else {
            continue;
        };
        match name.as_str() {
            "package" => package = token.attr("name").unwrap_or("").to_string(),
            "sourcefile" => {
                let file = token.attr("name").unwrap_or("");
                let path = if package.is_empty() {
                    file.to_string()
                } else {
                    format!("{package}/{file}")
                };
                out.push((path, Vec::new()));
            }
            "line" => {
                let n = |k: &str| token.attr(k).and_then(|v| v.parse().ok()).unwrap_or(0);
                if let Some((_, lines)) = out.last_mut() {
                    lines.push(Line {
                        number: n("nr"),
                        missed: n("mi"),
                        covered: n("ci"),
                        missed_branches: n("mb"),
                        covered_branches: n("cb"),
                    });
                }
            }
            _ => {}
        }
    }
    out
}

/// A report's lines as hits per file of `project` (found in its source
/// folders; one not found is left out).
pub fn file_hits(text: &str, project: &Path) -> Vec<FileHits> {
    let roots = junit::source_roots(project);
    parse_report(text)
        .into_iter()
        .filter_map(|(name, lines)| {
            let path = roots.iter().map(|r| r.join(&name)).find(|p| p.is_file())?;
            let lines = lines
                .into_iter()
                .filter(|l| l.number > 0)
                .map(|l| LineHits {
                    line: l.number as usize - 1,
                    hits: u64::from(l.covered > 0),
                    partial: l.covered > 0 && (l.missed > 0 || l.missed_branches > 0),
                })
                .collect();
            Some(FileHits { path, lines })
        })
        .collect()
}

/// Several reports' files as one list: a file met twice (a project's
/// sources in two reports) takes the most of each line.
pub fn merge(all: Vec<FileHits>) -> Vec<FileHits> {
    let mut by: BTreeMap<PathBuf, BTreeMap<usize, LineHits>> = BTreeMap::new();
    for file in all {
        let lines = by.entry(file.path).or_default();
        for line in file.lines {
            lines
                .entry(line.line)
                .and_modify(|l| {
                    if line.hits > l.hits || (line.hits == l.hits && !line.partial) {
                        *l = line;
                    }
                })
                .or_insert(line);
        }
    }
    by.into_iter()
        .map(|(path, lines)| FileHits {
            path,
            lines: lines.into_values().collect(),
        })
        .collect()
}

/// The last lines of a run's output, for what the tool says.
fn last_words(text: &str) -> String {
    let lines: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).collect();
    lines[lines.len().saturating_sub(8)..].join("\n")
}

/// What a run's arguments are from a `run.json` row of a build tool's
/// type: Fleet's `tasks` (Gradle's tasks, Maven's goals and phases) and
/// `args`; a `command` row's arguments where its program is the build
/// tool's (`programs`). `None` for a row that runs no tests (`is_test`).
fn row_args(
    row: &serde_json::Value,
    kind: &str,
    programs: &[&str],
    is_test: fn(&Command) -> bool,
) -> Option<Vec<String>> {
    let config: crate::RunConfig = serde_json::from_value(row.clone()).ok()?;
    let strings = |key: &str| -> Vec<String> {
        match config.rest.get(key) {
            Some(serde_json::Value::Array(list)) => list
                .iter()
                .filter_map(|v| v.as_str().map(str::to_string))
                .collect(),
            Some(serde_json::Value::String(text)) => crate::node::split_words(text),
            _ => Vec::new(),
        }
    };
    let (program, args) = if config.kind == kind {
        let mut args = strings("tasks");
        args.extend(config.args.iter().cloned());
        (programs[0].to_string(), args)
    } else if config.kind == "command" {
        let program = config.program.clone()?;
        if !programs.contains(&junit::program_name(&program)) {
            return None;
        }
        (program, config.args.clone())
    } else {
        return None;
    };
    let command = Command {
        program,
        args: args.clone(),
        cwd: PathBuf::new(),
        env: Vec::new(),
        display: String::new(),
    };
    is_test(&command).then_some(args)
}

/// A scratch file name for one run's report.
fn report_path(prefix: &str) -> PathBuf {
    use std::sync::atomic::{AtomicUsize, Ordering};
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    std::env::temp_dir().join(format!(
        "weep-{prefix}-{}-{}.xml",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ))
}

/// The arguments of Gradle's coverage run of `args` (a row's tasks and
/// options): WEEP's init script with `weep.jacoco.xml` naming `report`.
pub fn gradle_args(args: &[String], script: &Path, report: &Path) -> Vec<String> {
    let mut line = gradle::run_args(args, Some(script));
    line.push(format!("-Dweep.jacoco.xml={}", report.display()));
    line
}

/// The `coverage` lines of a Gradle run with WEEP's script: each
/// project's folder and its report.
pub fn gradle_reports(output: &str) -> Vec<(PathBuf, PathBuf)> {
    output
        .lines()
        .filter_map(|l| l.trim_end().strip_prefix(gradle::PREFIX))
        .filter_map(|json| serde_json::from_str::<serde_json::Value>(json).ok())
        .filter(|v| v.get("e").and_then(|e| e.as_str()) == Some("coverage"))
        .filter_map(|v| {
            let s = |k: &str| v.get(k).and_then(|x| x.as_str()).map(PathBuf::from);
            Some((s("dir")?, s("file")?))
        })
        .collect()
}

/// What a Gradle run says of its failed tests: the script's failed
/// results as `<class>.<name>`, else Gradle's last lines.
pub fn gradle_failed_words(output: &str) -> String {
    let failed: Vec<String> = output
        .lines()
        .filter_map(|l| l.trim_end().strip_prefix(gradle::PREFIX))
        .filter_map(|json| serde_json::from_str::<serde_json::Value>(json).ok())
        .filter(|v| {
            v.get("e").and_then(|e| e.as_str()) == Some("end")
                && v.get("result").and_then(|e| e.as_str()) == Some("FAILURE")
        })
        .filter_map(|v| {
            let class = v.get("cls")?.as_str()?;
            let name = v.get("name")?.as_str()?;
            Some(format!("{}.{name} failed", junit::simple_name(class)))
        })
        .collect();
    if failed.is_empty() {
        last_words(output)
    } else {
        failed.join("\n")
    }
}

/// Runs a build tool for coverage in `root` through `processes`: its
/// output and whether it succeeded. The init script's messages to WEEP are
/// not shown.
fn run(
    program: &str,
    args: &[String],
    root: &Path,
    env: &[(String, String)],
    processes: &dyn Processes,
) -> Result<(String, bool), String> {
    let command = CargoCommand {
        program: program.into(),
        args: args.to_vec(),
        cwd: root.to_path_buf(),
        env: env.to_vec(),
    };
    let output = processes.run(&command, Show::Without(gradle::PREFIX))?;
    Ok((
        format!("{}{}", output.stdout, output.stderr),
        output.success,
    ))
}

/// Runs Gradle's tests under JaCoCo in `root` with `args` and reads each
/// project's report. Blocking. The tests failing still gives the lines
/// that ran.
pub fn gradle_cover(
    root: &Path,
    _output: Option<&Path>,
    args: &[String],
    processes: &dyn Processes,
) -> Result<Coverage, String> {
    gradle_cover_with(root, args, &[], processes)
}

/// [`gradle_cover`] with more variables for Gradle's process.
pub fn gradle_cover_with(
    root: &Path,
    args: &[String],
    env: &[(String, String)],
    processes: &dyn Processes,
) -> Result<Coverage, String> {
    // The one program rule (`crate::jvm::program`); a wrapper that lost
    // its mode runs through `sh`. The machine's Gradle in place of a
    // wrapper not downloaded is said (`crate::jvm::wrapper_notice`).
    let start = crate::jvm::gradle_program(root);
    let notice = crate::jvm::wrapper_notice(&start.program, &start.args, root);
    with_notice(gradle_cover_on(start, root, args, env, processes), notice)
}

fn gradle_cover_on(
    start: crate::jvm::Line,
    root: &Path,
    args: &[String],
    env: &[(String, String)],
    processes: &dyn Processes,
) -> Result<Coverage, String> {
    let script = gradle::write_script(&std::env::temp_dir())
        .ok_or_else(|| "WEEP's Gradle init script could not be written".to_string())?;
    let report = report_path("jacoco");
    let mut line = start.args;
    line.extend(gradle_args(args, &script, &report));
    let (said, success) = run(&start.program, &line, root, env, processes)?;
    let mut files = Vec::new();
    let mut any = false;
    for (project, file) in gradle_reports(&said) {
        if let Ok(text) = std::fs::read_to_string(&file) {
            any = true;
            files.extend(file_hits(&text, &junit::spelled(&project, root)));
        }
        let _ = std::fs::remove_file(&file);
    }
    if !any {
        return Err(format!(
            "Gradle wrote no JaCoCo report:\n{}",
            last_words(&said)
        ));
    }
    Ok(Coverage {
        files: merge(files),
        through: "Gradle's JaCoCo".into(),
        tests_failed: (!success).then(|| gradle_failed_words(&said)),
    })
}

/// The arguments of Maven's coverage run of `args` (a row's phases and
/// options): JaCoCo's agent before them, its report after, failed tests
/// not stopping the build.
pub fn maven_args(args: &[String]) -> Vec<String> {
    let mut line = vec![
        "-Dmaven.test.failure.ignore=true".to_string(),
        format!("{JACOCO}:prepare-agent"),
    ];
    line.extend(super::surefire::run_args(args));
    line.push(format!("{JACOCO}:report"));
    line
}

/// Each module's `target/site/jacoco/jacoco.xml` below `root` (four
/// levels) written at or after `since`, with the module's folder.
pub fn maven_reports(root: &Path, since: SystemTime) -> Vec<(PathBuf, PathBuf)> {
    let mut out = Vec::new();
    for dir in super::surefire::modules(root).into_values() {
        let file = dir.join("target/site/jacoco/jacoco.xml");
        let fresh = std::fs::metadata(&file)
            .and_then(|m| m.modified())
            .is_ok_and(|m| m >= since);
        if fresh {
            out.push((dir, file));
        }
    }
    out.sort();
    out
}

/// What a Maven run says of its failed tests: Surefire's `Failures:` and
/// `Errors:` lists, else Maven's last lines.
pub fn maven_failed_words(output: &str) -> Option<String> {
    let lines: Vec<String> = output.lines().map(|l| l.trim_end().to_string()).collect();
    let mut out = Vec::new();
    let mut inside = false;
    for line in &lines {
        let bare = line
            .trim_start_matches("[ERROR] ")
            .trim_start_matches("[INFO] ");
        if bare == "Failures: " || bare == "Failures:" || bare == "Errors: " || bare == "Errors:" {
            inside = true;
            continue;
        }
        if inside {
            match bare.strip_prefix("  ") {
                Some(item) => out.push(item.trim().to_string()),
                None => inside = false,
            }
        }
    }
    (!out.is_empty()).then(|| out.join("\n"))
}

/// Runs Maven's tests under JaCoCo in `root` with `args` and reads each
/// module's report. Blocking.
pub fn maven_cover(
    root: &Path,
    _output: Option<&Path>,
    args: &[String],
    processes: &dyn Processes,
) -> Result<Coverage, String> {
    maven_cover_with(root, args, &[], processes)
}

/// [`maven_cover`] with more variables for Maven's process.
pub fn maven_cover_with(
    root: &Path,
    args: &[String],
    env: &[(String, String)],
    processes: &dyn Processes,
) -> Result<Coverage, String> {
    let start = crate::jvm::maven_program(root);
    let notice = crate::jvm::wrapper_notice(&start.program, &start.args, root);
    with_notice(maven_cover_on(start, root, args, env, processes), notice)
}

fn maven_cover_on(
    start: crate::jvm::Line,
    root: &Path,
    args: &[String],
    env: &[(String, String)],
    processes: &dyn Processes,
) -> Result<Coverage, String> {
    let since = SystemTime::now() - Duration::from_secs(2);
    let mut line = start.args;
    line.extend(maven_args(args));
    let (said, success) = run(&start.program, &line, root, env, processes)?;
    let mut files = Vec::new();
    let reports = maven_reports(root, since);
    for (module, file) in &reports {
        if let Ok(text) = std::fs::read_to_string(file) {
            files.extend(file_hits(&text, module));
        }
    }
    if reports.is_empty() {
        return Err(format!(
            "Maven wrote no JaCoCo report:\n{}",
            last_words(&said)
        ));
    }
    let failed = maven_failed_words(&said).or_else(|| (!success).then(|| last_words(&said)));
    Ok(Coverage {
        files: merge(files),
        through: "Maven's JaCoCo plugin".into(),
        tests_failed: failed,
    })
}

/// A coverage run's result with the wrapper rule's words
/// (`crate::jvm::wrapper_notice`), where there are any: after how it was
/// measured, which the Coverage tool's status line shows, or after the
/// error it shows in its place.
pub fn with_notice(
    result: Result<Coverage, String>,
    notice: Option<String>,
) -> Result<Coverage, String> {
    let Some(notice) = notice else {
        return result;
    };
    match result {
        Ok(mut coverage) => {
            coverage.through = format!("{} ({notice})", coverage.through);
            Ok(coverage)
        }
        Err(e) => Err(format!("{e}\n{notice}")),
    }
}

/// How Gradle runs tests under coverage: a `gradle` row's tasks and
/// arguments (a `command` row of Gradle's), else every project's `test`.
pub const GRADLE_COVERER: Coverer = Coverer {
    args: |row| row_args(row, "gradle", &["gradle", "gradlew"], gradle::is_test),
    all: ("all the projects' tests", &["test"]),
    run: gradle_cover,
};

/// How Maven runs tests under coverage: a `maven` row's goals and
/// arguments (a `command` row of Maven's), else every module's `test`.
pub const MAVEN_COVERER: Coverer = Coverer {
    args: |row| row_args(row, "maven", &["mvn", "mvnw"], super::surefire::is_test),
    all: ("all the modules' tests", &["test"]),
    run: maven_cover,
};

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use weep_cargo::command::Unwatched;

    /// The wrapper rule's words reach the Coverage tool: after how it was
    /// measured, or after the error; nothing added without them.
    #[test]
    fn a_coverage_run_says_the_wrapper_it_passed_over() {
        let ok = || {
            Ok(Coverage {
                files: Vec::new(),
                through: "Gradle's JaCoCo".into(),
                tests_failed: None,
            })
        };
        let words =
            "gradle from PATH; this project's wrapper asks for Gradle 8.7, not yet downloaded";
        assert_eq!(
            with_notice(ok(), Some(words.into())).unwrap().through,
            format!("Gradle's JaCoCo ({words})")
        );
        assert_eq!(with_notice(ok(), None).unwrap().through, "Gradle's JaCoCo");
        assert_eq!(
            with_notice(
                Err("Gradle wrote no JaCoCo report:\nx".into()),
                Some(words.into())
            )
            .unwrap_err(),
            format!("Gradle wrote no JaCoCo report:\nx\n{words}")
        );
    }

    const REPORT: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><!DOCTYPE report PUBLIC "-//JACOCO//DTD Report 1.1//EN" "report.dtd"><report name="app"><sessioninfo id="h-1" start="1" dump="2"/><package name="demo/app"><class name="demo/app/App" sourcefilename="App.java"><method name="greet" desc="(Ljava/lang/String;)Ljava/lang/String;" line="7"><counter type="INSTRUCTION" missed="0" covered="4"/></method></class><sourcefile name="App.java"><line nr="5" mi="3" ci="0" mb="0" cb="0"/><line nr="7" mi="0" ci="4" mb="0" cb="0"/><line nr="9" mi="2" ci="5" mb="1" cb="1"/><counter type="LINE" missed="1" covered="2"/></sourcefile><sourcefile name="Gone.java"><line nr="1" mi="0" ci="1" mb="0" cb="0"/></sourcefile></package></report>"#;

    #[test]
    fn a_report_gives_each_files_lines_ran_missed_and_partial() {
        let parsed = parse_report(REPORT);
        assert_eq!(parsed.len(), 2);
        assert_eq!(parsed[0].0, "demo/app/App.java");
        assert_eq!(
            parsed[0].1[2],
            Line {
                number: 9,
                missed: 2,
                covered: 5,
                missed_branches: 1,
                covered_branches: 1
            }
        );
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("src/main/java/demo/app/App.java");
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, "x").unwrap();
        let hits = file_hits(REPORT, dir.path());
        // A file not in the sources is left out.
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].path, file);
        let lines: Vec<(usize, u64, bool)> = hits[0]
            .lines
            .iter()
            .map(|l| (l.line, l.hits, l.partial))
            .collect();
        assert_eq!(lines, vec![(4, 0, false), (6, 1, false), (8, 1, true)]);
    }

    #[test]
    fn two_reports_of_one_file_take_the_most_of_each_line() {
        let l = |line, hits, partial| LineHits {
            line,
            hits,
            partial,
        };
        let a = FileHits {
            path: "/w/A.java".into(),
            lines: vec![l(1, 0, false), l(2, 1, true)],
        };
        let b = FileHits {
            path: "/w/A.java".into(),
            lines: vec![l(1, 1, false), l(2, 1, false), l(3, 0, false)],
        };
        let merged = merge(vec![a, b]);
        assert_eq!(merged.len(), 1);
        assert_eq!(
            merged[0].lines,
            vec![l(1, 1, false), l(2, 1, false), l(3, 0, false)]
        );
    }

    #[test]
    fn a_rows_arguments_are_its_tasks_and_args_when_it_runs_tests() {
        let gradle = json!({"type": "gradle", "name": "t", "tasks": [":app:test"], "args": ["--tests", "demo.A"]});
        assert_eq!(
            (GRADLE_COVERER.args)(&gradle),
            Some(vec![":app:test".into(), "--tests".into(), "demo.A".into()])
        );
        let build = json!({"type": "gradle", "name": "b", "tasks": ["assemble"]});
        assert_eq!((GRADLE_COVERER.args)(&build), None);
        let command =
            json!({"type": "command", "name": "c", "program": "./gradlew", "args": ["test"]});
        assert_eq!((GRADLE_COVERER.args)(&command), Some(vec!["test".into()]));
        let maven =
            json!({"type": "maven", "name": "m", "tasks": ["verify"], "args": ["-pl", "app"]});
        assert_eq!(
            (MAVEN_COVERER.args)(&maven),
            Some(vec!["verify".into(), "-pl".into(), "app".into()])
        );
        assert_eq!((MAVEN_COVERER.args)(&gradle), None);
        assert_eq!(
            (MAVEN_COVERER.args)(
                &json!({"type": "maven", "tasks": ["test"], "args": ["-DskipTests"]})
            ),
            None
        );
    }

    #[test]
    fn each_build_tools_line_runs_jacoco_around_the_tests() {
        let line = gradle_args(
            &["test".into()],
            Path::new("/c/s.gradle"),
            Path::new("/t/r.xml"),
        );
        assert_eq!(
            line,
            [
                "test",
                "--init-script",
                "/c/s.gradle",
                "--console=plain",
                "--continue",
                "-Dweep.jacoco.xml=/t/r.xml"
            ]
        );
        let line = maven_args(&["test".into(), "-Dtest=demo.A".into()]);
        assert_eq!(
            line,
            [
                "-Dmaven.test.failure.ignore=true",
                "org.jacoco:jacoco-maven-plugin:0.8.14:prepare-agent",
                "test",
                "-Dtest=demo.A",
                "-Dsurefire.failIfNoSpecifiedTests=false",
                "org.jacoco:jacoco-maven-plugin:0.8.14:report"
            ]
        );
    }

    #[test]
    fn the_runs_words_name_their_reports_and_failed_tests() {
        let output = "> Task :app:test\n\
            ##weep-test {\"e\":\"coverage\",\"task\":\":app:jacocoTestReport\",\"dir\":\"/w/app\",\"file\":\"/t/r.xml\"}\n\
            ##weep-test {\"e\":\"end\",\"task\":\":app:test\",\"name\":\"greetsWrong()\",\"cls\":\"demo.app.AppTest\",\"result\":\"FAILURE\"}\n\
            BUILD FAILED in 8s\n";
        assert_eq!(
            gradle_reports(output),
            vec![(PathBuf::from("/w/app"), PathBuf::from("/t/r.xml"))]
        );
        assert_eq!(gradle_failed_words(output), "AppTest.greetsWrong() failed");
        let maven = "[INFO] Results:\n[INFO] \n[ERROR] Failures: \n[ERROR]   CalcTest.halves:21 half of four ==> expected: <3> but was: <2>\n[ERROR] Errors: \n[ERROR]   CalcTest.throwsOne:50 IllegalState boom\n[INFO] \n[ERROR] Tests run: 9, Failures: 3\n";
        assert_eq!(
            maven_failed_words(maven).unwrap(),
            "CalcTest.halves:21 half of four ==> expected: <3> but was: <2>\nCalcTest.throwsOne:50 IllegalState boom"
        );
        assert_eq!(maven_failed_words("[INFO] BUILD SUCCESS"), None);
    }

    /// The hits of `file`'s 1-based lines, `(line, hits, partial)`.
    fn lines_of(coverage: &Coverage, file: &Path) -> Vec<(usize, u64, bool)> {
        let hits = coverage
            .files
            .iter()
            .find(|f| f.path == file)
            .unwrap_or_else(|| panic!("no {file:?} in {:#?}", coverage.files));
        hits.lines
            .iter()
            .map(|l| (l.line + 1, l.hits, l.partial))
            .collect()
    }

    /// `Calc.java`'s lines as the fixture's tests run them: `twice` and
    /// both ways of `half`'s `if`; the class's own constructor never.
    const CALC_LINES: [(usize, u64, bool); 6] = [
        (3, 0, false),
        (5, 1, false),
        (9, 1, false),
        (10, 1, false),
        (12, 1, false),
        (13, 0, false),
    ];

    #[test]
    fn the_real_gradle_measures_the_tests_through_jacoco() {
        use crate::testing::gradle::tests::{junit5_project, real_gradle};
        let scratch = tempfile::tempdir().unwrap();
        let Some(env) = real_gradle(scratch.path()) else {
            return;
        };
        let project = scratch.path().join("g5");
        junit5_project(&project);
        let row = json!({"type": "gradle", "name": "all", "tasks": ["test"], "args": ["--offline", "--no-daemon"]});
        let args = (GRADLE_COVERER.args)(&row).unwrap();
        let coverage = gradle_cover_with(&project, &args, &env, &Unwatched).unwrap();
        assert_eq!(coverage.through, "Gradle's JaCoCo");
        let calc = project.join("src/main/java/demo/Calc.java");
        let lines = lines_of(&coverage, &calc);
        assert_eq!(lines[1..5], CALC_LINES[1..5], "{lines:?}");
        assert!(coverage
            .tests_failed
            .as_deref()
            .unwrap()
            .contains("CalcTest.halves() failed"));
        // WEEP's report is gone; the project's own build folder has
        // Gradle's data, nothing else of WEEP's.
        assert!(!project.join("weep-gradle-tests.gradle").exists());
        assert!(project.join("build/jacoco/test.exec").is_file());
    }

    #[test]
    fn the_real_maven_measures_the_tests_through_jacoco() {
        use crate::testing::gradle::tests::{CALC, CALC_TEST};
        let scratch = tempfile::tempdir().unwrap();
        let Some((env, offline)) = crate::testing::surefire::tests::real_maven(scratch.path())
        else {
            return;
        };
        let project = scratch.path().join("m5");
        crate::testing::surefire::tests::project(&project);
        let _ = (CALC, CALC_TEST);
        let mut args =
            (MAVEN_COVERER.args)(&json!({"type": "maven", "name": "t", "tasks": ["test"]}))
                .unwrap();
        args.extend(offline);
        let coverage = maven_cover_with(&project, &args, &env, &Unwatched).unwrap();
        assert_eq!(coverage.through, "Maven's JaCoCo plugin");
        let calc = project.join("src/main/java/demo/Calc.java");
        let lines = lines_of(&coverage, &calc);
        assert_eq!(lines[1..5], CALC_LINES[1..5], "{lines:?}");
        assert!(coverage
            .tests_failed
            .as_deref()
            .unwrap()
            .contains("CalcTest.halves:21"));
    }
}
