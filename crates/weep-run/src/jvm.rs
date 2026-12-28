//! The Java and Kotlin pack's rung 2, the run half (`docs/java.md`, "Rung
//! 2: run"): Fleet's four JVM run types as command lines, the row a run
//! icon on a `main` starts, and the rows offered per build file.
//!
//! Fleet 1.48's types and fields (its `documentation.yaml`):
//!
//! - `gradle` "Run Gradle tasks": `tasks` (a JSON array), `args` ("Gradle
//!   command-line arguments"), `initScripts` ("Gradle scripts to be
//!   injected ... ("temp file prefix" : "text script content")"). The line
//!   is `gradle --init-script <file>... <tasks> <args>`: each script is
//!   written into WEEP's cache folder (`gradle-init`) under its prefix.
//! - `maven` "Run Maven commands": `tasks` ("Maven goals and phases to
//!   run"), `args`. The line is `mvn <tasks> <args>`.
//! - `maven-run` "Run JVM applications using Maven exec plugin commands":
//!   `mainClass` (`-Dexec.mainClass`), `module` (`--projects`), `args`
//!   (`-Dexec.args`). The line is `mvn [--projects <module>] compile
//!   exec:java -Dexec.mainClass=<class> [-Dexec.args=<args>]`: `exec:java`
//!   compiles nothing, so `compile` goes first.
//! - `java-source-run` "Run java source-code programs": `sourceFile`,
//!   `options` (JVM options, an element's words split as a shell would:
//!   Fleet's own example is `"--source 10"`), `args`. The line is `java
//!   <options> <sourceFile> <args>` (JEP 330, and JEP 458's programs of
//!   several files from Java 22).
//!
//! The program ([`program`], the one rule for runs, tests, debugging and
//! the build tools' rows): the project's wrapper (`gradlew` in the build's
//! root folder, the one with `settings.gradle[.kts]`; `mvnw` in the folder
//! of a `pom.xml` or one above it in the same reactor) once its
//! distribution is downloaded, else `gradle` or `mvn` (Fleet's
//! `maven.home` first), which the workspace's resolver finds on `PATH`,
//! else the wrapper all the same; for `java-source-run` `java`, the chosen
//! JDK's (`weep_toolchain`'s kind `jdk` puts its `bin` first and sets
//! `JAVA_HOME` for every process).
//!
//! **A run is the user's act** (decision 10): WEEP adds no `--offline`,
//! no `-o` and no `--no-daemon`, so a run fetches what the build needs and
//! leaves Gradle's daemon running, as the user's own shell would. What
//! WEEP adds to a line is only what the row's fields say, and Fleet's
//! `maven.user.settings` (`-s`) on a Maven line that names none.

use crate::config::RunConfig;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

pub mod program;

/// Fleet's run.json type for Gradle's tasks.
pub const GRADLE: &str = "gradle";
/// Fleet's run.json type for Maven's goals and phases.
pub const MAVEN: &str = "maven";
/// Fleet's run.json type for a main class run by Maven's exec plugin.
pub const MAVEN_RUN: &str = "maven-run";
/// Fleet's run.json type for a Java source file run by `java`.
pub const SOURCE_RUN: &str = "java-source-run";

/// Whether rows of this `"type"` are this module's.
pub fn is_row(kind: &str) -> bool {
    matches!(kind, GRADLE | MAVEN | MAVEN_RUN | SOURCE_RUN)
}

/// What a row runs (in its `workingDir`, else the workspace's root).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    pub program: String,
    pub args: Vec<String>,
}

/// A text field, expanded and trimmed; `None` where empty.
fn text(row: &RunConfig, key: &str, x: &dyn Fn(&str) -> String) -> Option<String> {
    row.rest
        .get(key)
        .and_then(Value::as_str)
        .map(|s| x(s.trim()))
        .filter(|s| !s.is_empty())
}

/// A list field (`tasks`, `options`): a JSON array of strings, or one
/// string of words; each element expanded.
fn list(row: &RunConfig, key: &str, x: &dyn Fn(&str) -> String) -> Vec<String> {
    match row.rest.get(key) {
        Some(Value::Array(items)) => items
            .iter()
            .filter_map(Value::as_str)
            .map(x)
            .filter(|s| !s.trim().is_empty())
            .collect(),
        Some(Value::String(words)) => crate::node::split_words(&x(words)),
        _ => Vec::new(),
    }
}

/// The folder a row runs in: its `workingDir` (relative to `root` when not
/// absolute), else `root`.
pub fn row_dir(row: &RunConfig, root: &Path, x: &dyn Fn(&str) -> String) -> PathBuf {
    match row.working_dir.as_deref().filter(|d| !d.is_empty()) {
        Some(dir) => {
            let dir = x(dir);
            if Path::new(&dir).is_absolute() {
                PathBuf::from(dir)
            } else {
                root.join(dir)
            }
        }
        None => root.to_path_buf(),
    }
}

/// The command line of a row of one of the four types; a `gradle` row's
/// init scripts written into WEEP's cache folder.
pub fn row_line(row: &RunConfig, root: &Path, x: &dyn Fn(&str) -> String) -> Result<Line, String> {
    line_with_scripts_in(row, root, x, &cache_folder().join(INIT_DIR))
}

/// [`row_line`] with the folder a `gradle` row's init scripts go to.
pub fn line_with_scripts_in(
    row: &RunConfig,
    root: &Path,
    x: &dyn Fn(&str) -> String,
    scripts: &Path,
) -> Result<Line, String> {
    let dir = row_dir(row, root, x);
    let args: Vec<String> = row.args.iter().map(|a| x(a)).collect();
    match row.kind.as_str() {
        GRADLE => {
            let mut line = gradle_program(&dir);
            for file in init_scripts(row, scripts)? {
                line.args.push("--init-script".into());
                line.args.push(file.display().to_string());
            }
            line.args.extend(list(row, "tasks", x));
            line.args.extend(args);
            Ok(line)
        }
        MAVEN => {
            let mut line = maven_program(&dir);
            line.args.extend(list(row, "tasks", x));
            line.args.extend(maven_user_settings(&dir, &args));
            line.args.extend(args);
            Ok(line)
        }
        MAVEN_RUN => {
            let class = text(row, "mainClass", x)
                .ok_or_else(|| format!("'{}' names no mainClass", row.name))?;
            let mut line = maven_program(&dir);
            line.args.extend(maven_user_settings(&dir, &args));
            if let Some(module) = text(row, "module", x) {
                line.args.push("--projects".into());
                line.args.push(module);
            }
            line.args.push("compile".into());
            line.args.push("exec:java".into());
            line.args.push(format!("-Dexec.mainClass={class}"));
            if !args.is_empty() {
                line.args.push(format!("-Dexec.args={}", exec_args(&args)));
            }
            Ok(line)
        }
        SOURCE_RUN => {
            let file = text(row, "sourceFile", x)
                .ok_or_else(|| format!("'{}' names no sourceFile", row.name))?;
            let mut line = Line {
                program: JAVA.into(),
                args: Vec::new(),
            };
            for option in list(row, "options", &|s| s.to_string()) {
                line.args.extend(crate::node::split_words(&x(&option)));
            }
            line.args.push(file);
            line.args.extend(args);
            Ok(line)
        }
        other => Err(format!("'{other}' is no JVM run type")),
    }
}

/// The program a `java-source-run` row runs: the workspace's JDK's.
pub const JAVA: &str = "java";
/// Gradle where the build has no wrapper.
pub const GRADLE_PROGRAM: &str = "gradle";
/// Maven where the project has no wrapper.
pub const MAVEN_PROGRAM: &str = "mvn";

const MAVEN_WRAPPER: &str = if cfg!(windows) { "mvnw.cmd" } else { "mvnw" };

/// Gradle's settings files, which mark a build's root folder.
pub const GRADLE_SETTINGS: &[&str] = &["settings.gradle", "settings.gradle.kts"];
/// Gradle's build files, which mark a project's folder.
pub const GRADLE_BUILDS: &[&str] = &["build.gradle", "build.gradle.kts"];
/// Maven's project file.
pub const POM: &str = "pom.xml";

fn has_any(dir: &Path, names: &[&str]) -> bool {
    names.iter().any(|n| dir.join(n).is_file())
}

/// The root folder of the Gradle build `dir` is in: the nearest folder
/// from `dir` up with a settings file, as Gradle looks for one; else the
/// nearest with a build file; else `dir`.
pub fn gradle_root(dir: &Path) -> PathBuf {
    dir.ancestors()
        .find(|d| has_any(d, GRADLE_SETTINGS))
        .or_else(|| dir.ancestors().find(|d| has_any(d, GRADLE_BUILDS)))
        .unwrap_or(dir)
        .to_path_buf()
}

/// A wrapper script as the program: itself where it may be executed, else
/// through `sh` (an unpacked archive may have lost its mode).
fn wrapper_line(script: &Path) -> Line {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let runs = std::fs::metadata(script).is_ok_and(|m| m.permissions().mode() & 0o111 != 0);
        if !runs {
            return Line {
                program: "sh".into(),
                args: vec![script.display().to_string()],
            };
        }
    }
    Line {
        program: script.display().to_string(),
        args: Vec::new(),
    }
}

/// The build tool a step's program and arguments start, by its name
/// without a Windows extension: `gradle`, `gradlew`, `mvn`, `mvnw`,
/// `java`, …; a wrapper started through `sh` ([`wrapper_line`]) is the
/// wrapper.
pub fn tool_name<'a>(program: &'a str, args: &'a [String]) -> &'a str {
    fn bare(path: &str) -> &str {
        let name = path.rsplit(['/', '\\']).next().unwrap_or(path);
        [".bat", ".cmd", ".exe"]
            .iter()
            .find_map(|ext| name.strip_suffix(ext))
            .unwrap_or(name)
    }
    match (bare(program), args.first().map(|a| bare(a))) {
        ("sh", Some(script @ ("gradlew" | "mvnw"))) => script,
        (name, _) => name,
    }
}

/// What `java <file>.java` prints of its findings (the source launcher
/// compiles in memory with `javac`, JDK 21 checked): `<file>.java:5:
/// error: message`, the file as the line named it (relative to the run's
/// folder). Read from a `java` step that names a `.java` file: a
/// `java-source-run` row's, for the Problems tool.
pub const JAVAC_LINES: weep_cargo::build::TextLines = weep_cargo::build::TextLines {
    source: "javac",
    prefixes: &[],
    extensions: &["java"],
    reads: |program, args| {
        tool_name(program, args) == "java" && args.iter().any(|a| a.ends_with(".java"))
    },
};

/// A chosen program as a line's start: a wrapper through [`wrapper_line`].
fn program_line(chosen: program::Program) -> Line {
    if chosen.is_wrapper() {
        return wrapper_line(Path::new(&chosen.program));
    }
    Line {
        program: chosen.program,
        args: Vec::new(),
    }
}

/// Gradle for a row run in `dir`, by the one rule ([`program::gradle`])
/// at the build's root: its wrapper once downloaded, else `gradle`.
pub fn gradle_program(dir: &Path) -> Line {
    program_line(program::gradle(&gradle_root(dir)))
}

/// The folder Maven's wrapper is looked for in, for a row run in `dir`:
/// the nearest folder from `dir` up that holds `mvnw` and is still the
/// reactor's (every folder between holds a `pom.xml`); else `dir`.
pub fn maven_wrapper_dir(dir: &Path) -> PathBuf {
    for d in dir.ancestors() {
        if d.join(MAVEN_WRAPPER).is_file() {
            return d.to_path_buf();
        }
        if !d.join(POM).is_file() {
            break;
        }
    }
    dir.to_path_buf()
}

/// Maven for a row run in `dir`, by the one rule ([`program::maven`]):
/// the reactor's `mvnw` once downloaded, else Fleet's `maven.home`'s or
/// `PATH`'s `mvn`.
pub fn maven_program(dir: &Path) -> Line {
    let home = program::maven_settings_of(dir).home;
    program_line(program::maven(&maven_wrapper_dir(dir), home.as_deref()))
}

/// What a Gradle or Maven line says before its output where the one rule
/// started the machine's program in place of the project's wrapper, whose
/// distribution is not downloaded (`program::passed_over_said`): for the
/// run tab, the Tests tool, a debug session's build and coverage. `None`
/// for any other line: a wrapper's, `java`'s, a program the rule would not
/// start here (the line names another).
pub fn wrapper_notice(program: &str, args: &[String], dir: &Path) -> Option<String> {
    wrapper_notice_with(
        program,
        args,
        dir,
        &|root| program::gradle(root),
        &|root, home| program::maven(root, home),
    )
}

/// [`wrapper_notice`] with the rule's two choices given (tests).
pub fn wrapper_notice_with(
    program: &str,
    args: &[String],
    dir: &Path,
    gradle: &dyn Fn(&Path) -> program::Program,
    maven: &dyn Fn(&Path, Option<&str>) -> program::Program,
) -> Option<String> {
    let (tool, root, chosen) = match tool_name(program, args) {
        GRADLE_PROGRAM => {
            let root = gradle_root(dir);
            let chosen = gradle(&root);
            (program::Tool::Gradle, root, chosen)
        }
        MAVEN_PROGRAM => {
            let root = maven_wrapper_dir(dir);
            let home = program::maven_settings_of(dir).home;
            let chosen = maven(&root, home.as_deref());
            (program::Tool::Maven, root, chosen)
        }
        _ => return None,
    };
    if chosen.program != program {
        return None;
    }
    program::passed_over_said(tool, &chosen, &root)
}

/// The row that runs the project's wrapper once (`gradlew --version`,
/// `mvnw --version`), so that it downloads its distribution: the build
/// tool's tree's [`program::Tool::download_label`], on the user's click.
/// A `command` row naming the wrapper itself (the one rule would start
/// the machine's program for a `gradle` or `maven` row), with nothing of
/// the servers' guard and no `--offline`.
pub fn wrapper_download_row(name: &str, script: &Path, dir: &Path) -> Value {
    let mut line = wrapper_line(script);
    line.args.push("--version".into());
    json!({
        "name": name,
        "type": "command",
        "program": line.program,
        "args": line.args,
        "workingDir": dir.display().to_string(),
    })
}

/// Fleet's `maven.user.settings` as `-s <file>` for a Maven line run in
/// `dir` whose words name no settings file themselves.
fn maven_user_settings(dir: &Path, words: &[String]) -> Vec<String> {
    let named = words
        .iter()
        .any(|w| w == "-s" || w == "--settings" || w.starts_with("--settings="));
    match program::maven_settings_of(dir).user_settings {
        Some(file) if !named && !file.is_empty() => vec!["-s".into(), file],
        _ => Vec::new(),
    }
}

/// A `gradle` row (Fleet's type) that runs `tasks` with `args` in `dir`:
/// what the build tool's tree, the Tests tool's rows and the gutter make.
pub fn gradle_row(name: &str, tasks: &[String], args: &[String], dir: &Path) -> Value {
    json!({
        "name": name,
        "type": GRADLE,
        "tasks": tasks,
        "args": args,
        "workingDir": dir.display().to_string(),
    })
}

/// A `maven` row (Fleet's type) that runs `tasks` (goals and phases) with
/// `args` in `dir`.
pub fn maven_row(name: &str, tasks: &[String], args: &[String], dir: &Path) -> Value {
    json!({
        "name": name,
        "type": MAVEN,
        "tasks": tasks,
        "args": args,
        "workingDir": dir.display().to_string(),
    })
}

/// `args` as one `-Dexec.args` value, which the exec plugin splits again:
/// a word with a space or a quote quoted with the quote it lacks.
pub fn exec_args(args: &[String]) -> String {
    args.iter()
        .map(|a| {
            if !a.is_empty() && !a.contains(|c: char| c.is_whitespace() || c == '"' || c == '\'') {
                a.clone()
            } else if a.contains('"') {
                format!("'{a}'")
            } else {
                format!("\"{a}\"")
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

// ---- Gradle's init scripts ----------------------------------------------------------

/// The folder under WEEP's cache folder that rows' init scripts are
/// written to.
const INIT_DIR: &str = "gradle-init";

/// WEEP's cache folder (`weep` under `%LOCALAPPDATA%` on Windows,
/// `~/Library/Caches` on macOS, else `$XDG_CACHE_HOME` or `~/.cache`, as
/// the app's), else the system's temporary folder.
pub(crate) fn cache_folder() -> PathBuf {
    let var = |k: &str| std::env::var_os(k).filter(|v| !v.is_empty());
    // The profile first on Windows (a `HOME` there is a Unix shell's).
    let (first, second) = if cfg!(windows) {
        ("USERPROFILE", "HOME")
    } else {
        ("HOME", "USERPROFILE")
    };
    let home = || var(first).or_else(|| var(second)).map(PathBuf::from);
    let base = if cfg!(windows) {
        var("LOCALAPPDATA").map(PathBuf::from).or_else(home)
    } else if cfg!(target_os = "macos") {
        home().map(|h| h.join("Library").join("Caches"))
    } else {
        var("XDG_CACHE_HOME")
            .map(PathBuf::from)
            .or_else(|| home().map(|h| h.join(".cache")))
    };
    base.map(|b| b.join("weep"))
        .unwrap_or_else(std::env::temp_dir)
}

/// A stable hash of a script's text, for its file's name (FNV-1a).
pub(crate) fn digest(text: &str) -> u64 {
    text.bytes().fold(0xcbf2_9ce4_8422_2325, |h, b| {
        (h ^ u64::from(b)).wrapping_mul(0x0000_0100_0000_01b3)
    })
}

/// A row's `initScripts` written out into `dir` (`gradle-init` under
/// WEEP's cache folder), in the object's order: each as
/// `<prefix>-<hash>.gradle` (the prefix's characters but letters, digits,
/// `-` and `_` as `_`). Its text is written as it is: Fleet's variables
/// are not expanded in it (a script's `$` is Groovy's). A file already
/// there with that text is left alone.
pub fn init_scripts(row: &RunConfig, dir: &Path) -> Result<Vec<PathBuf>, String> {
    let Some(scripts) = row.rest.get("initScripts").and_then(Value::as_object) else {
        return Ok(Vec::new());
    };
    let mut out = Vec::new();
    for (prefix, script) in scripts {
        let Some(script) = script.as_str() else {
            continue;
        };
        let script = script.to_string();
        let prefix: String = prefix
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                    c
                } else {
                    '_'
                }
            })
            .collect();
        let path = dir.join(format!("{prefix}-{:016x}.gradle", digest(&script)));
        if !std::fs::read_to_string(&path).is_ok_and(|have| have == script) {
            let error = |e: std::io::Error| format!("{}: {e}", path.display());
            std::fs::create_dir_all(dir).map_err(error)?;
            let temp = path.with_extension(format!("gradle.{}", std::process::id()));
            std::fs::write(&temp, &script).map_err(error)?;
            std::fs::rename(&temp, &path).map_err(error)?;
        }
        out.push(path);
    }
    Ok(out)
}

// ---- the build files read as text ---------------------------------------------------

/// A build file's text without its comments (`//` to the line's end and
/// `/* */`), strings kept: enough to read a plugin's id or a class's name.
fn uncommented(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    let mut quote: Option<char> = None;
    while let Some(c) = chars.next() {
        if let Some(q) = quote {
            out.push(c);
            if c == '\\' {
                out.extend(chars.next());
            } else if c == q {
                quote = None;
            }
            continue;
        }
        match (c, chars.peek()) {
            ('/', Some('/')) => {
                for c in chars.by_ref() {
                    if c == '\n' {
                        out.push('\n');
                        break;
                    }
                }
            }
            ('/', Some('*')) => {
                chars.next();
                let mut last = ' ';
                for c in chars.by_ref() {
                    if last == '*' && c == '/' {
                        break;
                    }
                    last = c;
                }
                out.push(' ');
            }
            ('"' | '\'', _) => {
                quote = Some(c);
                out.push(c);
            }
            _ => out.push(c),
        }
    }
    out
}

/// The string a key is given just after the key's name: `= "x"`, `.set("x")`
/// (`mainClass.set("x")`) or `("x")`, in either quote; none that is
/// computed (`"$x"`).
fn quoted_after(text: &str) -> Option<String> {
    let rest = text.trim_start();
    let rest = rest.strip_prefix(".set").unwrap_or(rest).trim_start();
    let rest = rest
        .strip_prefix('=')
        .or_else(|| rest.strip_prefix('('))?
        .trim_start();
    let q = rest.chars().next().filter(|c| matches!(c, '"' | '\''))?;
    let rest = &rest[1..];
    let name = rest[..rest.find(q)?].trim();
    (!name.is_empty() && !name.contains('$')).then(|| name.to_string())
}

/// What a Gradle build file says of running: whether it applies the
/// `application` plugin, and its main class where written as a string.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GradleApp {
    pub application: bool,
    pub main_class: Option<String>,
}

/// Reads a `build.gradle` or `build.gradle.kts` as text (nothing run):
/// `id 'application'`, `id("application")`, a bare `application` line in
/// `plugins { }`, `apply plugin: 'application'`; `mainClass = "x"`,
/// `mainClass.set("x")`, `mainClassName = 'x'`.
pub fn gradle_app(text: &str) -> GradleApp {
    let text = uncommented(text);
    let is_application = |statement: &str| {
        let words: String = statement.split_whitespace().collect();
        let words = words.trim_end_matches(';');
        matches!(
            words,
            "application"
                | "`application`"
                | "id'application'"
                | "id\"application\""
                | "id('application')"
                | "id(\"application\")"
        )
    };
    let in_block = plugins_blocks(&text)
        .iter()
        .flat_map(|block| block.split(['\n', ';']))
        .any(is_application);
    let applied = text.lines().any(|line| {
        let words: String = line.split_whitespace().collect();
        [
            "applyplugin:'application'",
            "applyplugin:\"application\"",
            "apply(plugin=\"application\")",
        ]
        .iter()
        .any(|form| words.starts_with(form))
    });
    let application = in_block || applied;
    let main_class = ["mainClassName", "mainClass"].iter().find_map(|key| {
        let mut rest = text.as_str();
        while let Some(at) = rest.find(key) {
            let after = &rest[at + key.len()..];
            let word_end = !after.starts_with(|c: char| c.is_alphanumeric() || c == '_');
            if word_end {
                if let Some(found) = quoted_after(after) {
                    return Some(found);
                }
            }
            rest = after;
        }
        None
    });
    GradleApp {
        application,
        main_class,
    }
}

/// The insides of a build file's `plugins { }` blocks (its text without
/// comments).
fn plugins_blocks(text: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut rest = text;
    while let Some(at) = rest.find("plugins") {
        let before_ok = rest[..at]
            .chars()
            .next_back()
            .is_none_or(|c| !c.is_alphanumeric() && c != '_' && c != '.');
        let after = &rest[at + "plugins".len()..];
        rest = after;
        let Some(open) = after.trim_start().strip_prefix('{') else {
            continue;
        };
        if !before_ok {
            continue;
        }
        let mut depth = 1;
        let end = open.char_indices().find_map(|(i, c)| {
            match c {
                '{' => depth += 1,
                '}' => depth -= 1,
                _ => {}
            }
            (depth == 0).then_some(i)
        });
        let Some(end) = end else { break };
        out.push(&open[..end]);
        rest = &open[end..];
    }
    out
}

/// The text of a pom's first element `<name>…</name>` outside comments.
fn pom_element(text: &str, name: &str) -> Option<String> {
    let open = format!("<{name}>");
    let close = format!("</{name}>");
    let mut rest = text;
    while let Some(at) = rest.find(&open) {
        let before = &rest[..at];
        // Inside a comment: an opening `<!--` with no `-->` after it.
        let in_comment = before
            .rfind("<!--")
            .is_some_and(|c| !before[c..].contains("-->"));
        let after = &rest[at + open.len()..];
        if !in_comment {
            let end = after.find(&close)?;
            let value = after[..end].trim();
            if !value.is_empty() {
                return Some(value.to_string());
            }
        }
        rest = after;
    }
    None
}

/// A `pom.xml`'s main class where it writes one: the exec plugin's
/// `<mainClass>` (or a jar manifest's), else the property `exec.mainClass`;
/// a `${property}` of the file followed once.
pub fn pom_main_class(text: &str) -> Option<String> {
    let found = pom_element(text, "mainClass").or_else(|| pom_element(text, "exec.mainClass"))?;
    let found = match found.strip_prefix("${").and_then(|p| p.strip_suffix('}')) {
        Some(property) => pom_element(text, property)?,
        None => found,
    };
    (!found.contains("${")).then_some(found)
}

/// A pom's own `<artifactId>` (the first outside its `<parent>`).
pub fn pom_artifact(text: &str) -> Option<String> {
    let without_parent = match (text.find("<parent>"), text.find("</parent>")) {
        (Some(a), Some(b)) if a < b => format!("{}{}", &text[..a], &text[b + "</parent>".len()..]),
        _ => text.to_string(),
    };
    pom_element(&without_parent, "artifactId")
}

/// The root project's name a settings file gives (`rootProject.name`).
fn settings_name(root: &Path) -> Option<String> {
    GRADLE_SETTINGS.iter().find_map(|n| {
        let text = uncommented(&std::fs::read_to_string(root.join(n)).ok()?);
        let at = text.find("rootProject.name")?;
        quoted_after(&text[at + "rootProject.name".len()..])
    })
}

// ---- the project a source file is in ------------------------------------------------

/// The Gradle project of the folder `dir`: its folder (the nearest with a
/// build file, inside the build's root) and the build's root.
pub fn gradle_project_of(dir: &Path) -> Option<(PathBuf, PathBuf)> {
    let project = dir.ancestors().find(|d| has_any(d, GRADLE_BUILDS))?;
    let root = gradle_root(project);
    Some((project.to_path_buf(), root))
}

/// A project's path in its build (`:`, `:app`, `:libs:core`), by its
/// folder below the build's root, as Gradle's `include` names a folder.
pub fn gradle_path(project: &Path, build_root: &Path) -> String {
    match project.strip_prefix(build_root) {
        Ok(rest) if !rest.as_os_str().is_empty() => rest
            .components()
            .map(|c| format!(":{}", c.as_os_str().to_string_lossy()))
            .collect(),
        _ => ":".into(),
    }
}

/// A task of a project as a path from the build's root (`run`, `:app:run`).
fn task_path(path: &str, task: &str) -> String {
    if path == ":" {
        task.to_string()
    } else {
        format!("{path}:{task}")
    }
}

/// The Maven module of the folder `dir` and its reactor's root: the
/// nearest folder with a `pom.xml`, and the highest folder above it whose
/// every folder down to it holds one.
pub fn maven_module_of(dir: &Path) -> Option<(PathBuf, PathBuf)> {
    let module = dir.ancestors().find(|d| d.join(POM).is_file())?;
    let root = module
        .ancestors()
        .take_while(|d| d.join(POM).is_file())
        .last()
        .unwrap_or(module);
    Some((module.to_path_buf(), root.to_path_buf()))
}

/// `path` relative to `root` with `/` between its parts where it is below
/// it, else whole.
fn relative(path: &Path, root: &Path) -> String {
    crate::dotnet::relative(path, root)
}

/// The `workingDir` of a row run in `dir`: `None` for the root itself.
fn working(dir: &Path, root: &Path) -> Option<String> {
    let rel = relative(dir, root);
    (!rel.is_empty()).then_some(rel)
}

/// The init script that registers a `JavaExec` task running `class` on a
/// source set's run time class path in the project at `path`, once the
/// project has the `java` plugin (Kotlin's JVM plugin applies it).
pub fn main_init_script(path: &str, task: &str, class: &str, source_set: &str) -> String {
    format!(
        "// Written by WEEP for a run icon: runs {class} of the project {path}.\n\
         allprojects {{ p ->\n\
         \x20   if (p.path == '{path}') {{\n\
         \x20       p.plugins.withId('java') {{\n\
         \x20           p.tasks.register('{task}', JavaExec) {{\n\
         \x20               description = 'Runs {class}.'\n\
         \x20               classpath = p.sourceSets.{source_set}.runtimeClasspath\n\
         \x20               mainClass.set('{class}')\n\
         \x20           }}\n\
         \x20       }}\n\
         \x20   }}\n\
         }}\n"
    )
}

/// The task name an init script gives a run of `class`: its simple name
/// and `.main` (`App.main`).
pub fn main_task(class: &str) -> String {
    let simple = class.rsplit('.').next().unwrap_or(class);
    format!("{simple}.main")
}

/// Whether a source file is a test's (under a `src/test` folder), whose
/// main runs on the test source set's class path.
fn in_tests(file: &Path) -> bool {
    let parts: Vec<_> = file
        .components()
        .map(|c| c.as_os_str().to_string_lossy().into_owned())
        .collect();
    parts.windows(2).any(|w| w[0] == "src" && w[1] == "test")
}

/// What a run icon on the `main` of the source file `file` starts, `class`
/// being the class the JVM starts for it (`weep_syntax`'s `main_class`):
///
/// - in a Gradle project (a build file in its folder or above): the
///   project's `run` task where it applies `application` with this class
///   as its main (or names none), else a task its row's init script
///   registers ([`main_init_script`]); run in the build's root;
/// - else in a Maven module: `maven-run` with the class, the module by its
///   path from the reactor's root, run there;
/// - else a Java file: `java-source-run` of the file, run in its folder;
///   a Kotlin file alone has no run (nothing compiles it but a build).
///
/// Reads the build files; starts nothing.
pub fn launch_of(file: &Path, root: &Path, class: &str) -> Option<Value> {
    let dir = file.parent()?;
    let simple = class.rsplit('.').next().unwrap_or(class);
    if let Some((project, build)) = gradle_project_of(dir) {
        let path = gradle_path(&project, &build);
        let app = GRADLE_BUILDS
            .iter()
            .find_map(|n| std::fs::read_to_string(project.join(n)).ok())
            .map(|t| gradle_app(&t))
            .unwrap_or_default();
        let own = app.application
            && !in_tests(file)
            && app.main_class.as_deref().is_none_or(|m| m == class);
        let mut row = if own {
            json!({"type": GRADLE, "name": simple, "tasks": [task_path(&path, "run")]})
        } else {
            let task = main_task(class);
            let set = if in_tests(file) { "test" } else { "main" };
            json!({
                "type": GRADLE,
                "name": simple,
                "tasks": [task_path(&path, &task)],
                "initScripts": {"run-main": main_init_script(&path, &task, class, set)},
            })
        };
        if let Some(dir) = working(&build, root) {
            row["workingDir"] = dir.into();
        }
        return Some(row);
    }
    if let Some((module, reactor)) = maven_module_of(dir) {
        let mut row = json!({"type": MAVEN_RUN, "name": simple, "mainClass": class});
        if module != reactor {
            row["module"] = relative(&module, &reactor).into();
        }
        if let Some(dir) = working(&reactor, root) {
            row["workingDir"] = dir.into();
        }
        return Some(row);
    }
    if file.extension().is_some_and(|e| e == "java") {
        let mut row = json!({
            "type": SOURCE_RUN,
            "name": simple,
            "sourceFile": file.file_name()?.to_string_lossy(),
        });
        if let Some(dir) = working(dir, root) {
            row["workingDir"] = dir.into();
        }
        return Some(row);
    }
    None
}

// ---- the rows offered per build file ------------------------------------------------

/// Whether the file index's path lies in a folder no build file of a
/// project is looked for in: a build's output (`build`, `target`, `out`),
/// a tool's own (`.gradle`, `.mvn`, `node_modules`), a hidden one.
pub fn in_build_output(path: &Path) -> bool {
    let parent = path.parent().unwrap_or(Path::new(""));
    parent.components().any(|c| {
        let name = c.as_os_str().to_string_lossy();
        name.starts_with('.') || matches!(&*name, "build" | "target" | "out" | "node_modules")
    })
}

/// A task as its full path from the build's root (`:run`, `:app:run`).
fn full_task(path: &str, task: &str) -> String {
    if path == ":" {
        format!(":{task}")
    } else {
        format!("{path}:{task}")
    }
}

/// Whether a `gradle` row runs the task `want` (a full path) of the build
/// whose root is `build`: one of its tasks, read from the folder the row
/// runs in, is that path.
fn runs_task(row: &RunConfig, root: &Path, build: &Path, want: &str) -> bool {
    let same = |s: &str| s.to_string();
    let dir = row_dir(row, root, &same);
    if gradle_root(&dir) != build {
        return false;
    }
    let here = gradle_project_of(&dir).map_or_else(|| ":".into(), |(p, b)| gradle_path(&p, &b));
    list(row, "tasks", &same).iter().any(|t| {
        let full = if t.starts_with(':') {
            t.clone()
        } else {
            full_task(&here, t)
        };
        full == want
    })
}

/// The rows offered for a workspace's build files (`files` relative to
/// `root`, as the file index has them): a `gradle` row running `run` for
/// each Gradle project that applies `application`, and a `maven-run` row
/// for each `pom.xml` that names its main class. A run.json row that runs
/// the same (`existing`) takes its place, as does one of the same name;
/// two offered rows of one name are told apart by their folders. Nothing
/// is written: a row goes into run.json when the user edits it. Reads the
/// build files; starts nothing.
pub fn offered_rows(root: &Path, files: &[&str], existing: &[RunConfig]) -> Vec<RunConfig> {
    let same = |s: &str| s.to_string();
    // Each row with its name and its project's folder.
    let mut found: Vec<(String, PathBuf, Value)> = Vec::new();
    let mut builds: Vec<&Path> = files
        .iter()
        .map(Path::new)
        .filter(|p| !in_build_output(p))
        .filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| GRADLE_BUILDS.contains(&n) || n == POM)
        })
        .collect();
    builds.sort();
    for file in builds {
        let path = root.join(file);
        let Some(dir) = path.parent() else { continue };
        let Ok(content) = std::fs::read_to_string(&path) else {
            continue;
        };
        if file.file_name().is_some_and(|n| n == POM) {
            let Some(class) = pom_main_class(&content) else {
                continue;
            };
            let Some((module, reactor)) = maven_module_of(dir) else {
                continue;
            };
            let taken = existing.iter().any(|row| {
                row.kind == MAVEN_RUN && text(row, "mainClass", &same).as_deref() == Some(&*class)
            });
            if taken {
                continue;
            }
            let name = pom_artifact(&content).unwrap_or_else(|| folder_name(dir));
            let mut row = json!({"type": MAVEN_RUN, "name": name, "mainClass": class});
            if module != reactor {
                row["module"] = relative(&module, &reactor).into();
            }
            if let Some(dir) = working(&reactor, root) {
                row["workingDir"] = dir.into();
            }
            found.push((name, module, row));
            continue;
        }
        if !gradle_app(&content).application {
            continue;
        }
        let build = gradle_root(dir);
        let gpath = gradle_path(dir, &build);
        let want = full_task(&gpath, "run");
        let taken = existing
            .iter()
            .any(|row| row.kind == GRADLE && runs_task(row, root, &build, &want));
        if taken {
            continue;
        }
        let name = if dir == build {
            settings_name(&build).unwrap_or_else(|| folder_name(dir))
        } else {
            folder_name(dir)
        };
        let mut row = json!({"type": GRADLE, "name": name, "tasks": [task_path(&gpath, "run")]});
        if let Some(dir) = working(&build, root) {
            row["workingDir"] = dir.into();
        }
        found.push((name, dir.to_path_buf(), row));
    }
    let names: Vec<String> = found.iter().map(|(n, _, _)| n.clone()).collect();
    found
        .into_iter()
        .filter_map(|(name, dir, mut row)| {
            let place = relative(&dir, root);
            let shared = names.iter().filter(|n| **n == name).count() > 1;
            let name = if shared && !place.is_empty() {
                format!("{name} ({place})")
            } else {
                name
            };
            if existing.iter().any(|r| r.name == name) {
                return None;
            }
            row["name"] = name.into();
            serde_json::from_value(row).ok()
        })
        .collect()
}

fn folder_name(dir: &Path) -> String {
    dir.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "app".into())
}

#[cfg(test)]
mod tests;
