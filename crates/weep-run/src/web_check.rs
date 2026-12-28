//! `weep.web-check`, WEEP's own `run.json` type (`docs/web/checkers.md`):
//! a package's own checker over its whole project, in one run: `tsc`,
//! `vue-tsc`, `svelte-check` or `astro-check` (what `astro check` runs).
//!
//! - `workingDir` (Fleet's own field): the package's folder.
//! - `checker`: the checker's name; [`Checker::of`] chooses when absent.
//! - `tsconfig`: the one configuration to check with; when absent the
//!   folder's `tsconfig.json` (else `jsconfig.json`) and every project its
//!   `references` lead to ([`configs`]).
//!
//! **What runs is what the project has**: the checker's package listed in a
//! `package.json` at or above the folder and installed in a `node_modules`
//! there or further up, as Node resolves it; its script is started with the
//! workspace's `node`. Never `npx`, never a download, no `.bin` shim (a
//! `.cmd` on Windows).
//!
//! **Nothing is written into the project.** `tsc -b` is not used for
//! `references`: TypeScript before 5.6 refuses it with `--noEmit`, later
//! ones refuse a reference between composite projects under it (TS6310),
//! and all of them write a `.tsbuildinfo` beside each project. So each
//! project is checked with `-p`, one after the other. `--noEmit` alone
//! still writes that file for an `incremental` or `composite` project, and
//! neither option can be switched off for a project that has the other
//! options that need them; so both checkers of TypeScript's kind are told
//! `--incremental true` with a file in WEEP's cache folder, which every
//! project takes (and which makes the next check quicker).

use crate::config::RunConfig;
use serde_json::{json, Value};
use std::path::{Component, Path, PathBuf};

/// The row's `"type"`.
pub const TYPE: &str = "weep.web-check";

/// The folder of the checkers' incremental state in WEEP's cache folder.
const STATE_DIR: &str = "web-check";

/// No more projects than this are checked in one run (an estimate; it also
/// keeps the command line within what Windows takes).
const PROJECT_LIMIT: usize = 50;

/// Between two steps' arguments in what [`STEPS`] reads.
const NEXT: &str = "::next::";

/// Several checks as one process: `node -e` runs the steps one after the
/// other, a failed one not keeping the next from running, each after its
/// command line; its exit code is the first that was not 0. A step of its
/// line alone starts nothing.
const STEPS: &str = "const {spawnSync}=require('child_process'),{writeSync}=require('fs');\
let code=0;const steps=[[]];\
for(const a of process.argv.slice(1))a==='::next::'?steps.push([]):steps[steps.length-1].push(a);\
for(const [line,...args] of steps){writeSync(1,line+'\\n');if(!args.length)continue;\
const r=spawnSync(process.execPath,args,{stdio:'inherit'});\
if(r.error)writeSync(2,String(r.error)+'\\n');\
if(r.status!==0)code=code||r.status||1}\
process.exit(code)";

pub fn is_row(kind: &str) -> bool {
    kind == TYPE
}

/// A checker of a web project.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Checker {
    Tsc,
    VueTsc,
    SvelteCheck,
    AstroCheck,
}

/// The checkers of single-file components: each reads the plain scripts of
/// the project too, so it goes before `tsc`.
const FRAMEWORKS: [(Checker, &[&str]); 3] = [
    (Checker::AstroCheck, &["astro"]),
    (Checker::SvelteCheck, &["svelte"]),
    (Checker::VueTsc, &["vue", "nuxt"]),
];

impl Checker {
    pub const ALL: [Checker; 4] = [
        Checker::Tsc,
        Checker::VueTsc,
        Checker::SvelteCheck,
        Checker::AstroCheck,
    ];

    /// Its program's name, and the row's `checker`.
    pub fn name(self) -> &'static str {
        match self {
            Checker::Tsc => "tsc",
            Checker::VueTsc => "vue-tsc",
            Checker::SvelteCheck => "svelte-check",
            Checker::AstroCheck => "astro-check",
        }
    }

    pub fn from_name(name: &str) -> Option<Checker> {
        Checker::ALL.into_iter().find(|c| c.name() == name.trim())
    }

    /// The npm package it comes in.
    pub fn package(self) -> &'static str {
        match self {
            Checker::Tsc => "typescript",
            Checker::VueTsc => "vue-tsc",
            Checker::SvelteCheck => "svelte-check",
            Checker::AstroCheck => "@astrojs/check",
        }
    }

    /// The checker of the package in `dir`: from its folder up, the first
    /// `package.json` that lists a framework says which one's (the
    /// package's own before a monorepo's), else `tsc`; only one that is
    /// itself listed at or above `dir` and installed, and, for the two that
    /// check nothing without one, only beside a `tsconfig.json` or a
    /// `jsconfig.json` of the package's own. Reads files alone.
    pub fn of(dir: &Path) -> Option<Checker> {
        let listed: Vec<Vec<String>> = dir
            .ancestors()
            .map(|at| dependencies(&at.join("package.json")))
            .collect();
        let has = |checker: Checker| {
            let package = checker.package();
            listed.iter().flatten().any(|d| d == package)
                && installed(checker, dir).is_some()
                && (matches!(checker, Checker::SvelteCheck | Checker::AstroCheck)
                    || config_of(dir).is_some())
        };
        listed
            .iter()
            .flat_map(|names| {
                FRAMEWORKS
                    .iter()
                    .filter(|(_, of)| of.iter().any(|f| names.iter().any(|n| n == f)))
            })
            .map(|(checker, _)| *checker)
            .chain([Checker::Tsc])
            .find(|c| has(*c))
    }
}

/// The names in a `package.json`'s four dependency tables.
fn dependencies(file: &Path) -> Vec<String> {
    let json = std::fs::read_to_string(file)
        .ok()
        .and_then(|t| serde_json::from_str::<Value>(&t).ok())
        .unwrap_or_default();
    [
        "dependencies",
        "devDependencies",
        "peerDependencies",
        "optionalDependencies",
    ]
    .iter()
    .filter_map(|table| json.get(table)?.as_object())
    .flat_map(|table| table.keys().cloned())
    .collect()
}

/// An installed checker.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Installed {
    /// The script `node` runs: its package's `bin`.
    pub script: PathBuf,
    /// Major and minor, 0 where the package's version is not read.
    pub version: (u32, u32),
}

/// The first `node_modules/<package>` at or above `dir`, as Node resolves
/// it.
pub fn installed(checker: Checker, dir: &Path) -> Option<Installed> {
    let (package, json) = package_at(checker.package(), dir)?;
    let bin = match json.get("bin")? {
        Value::String(path) => path.as_str(),
        Value::Object(map) => map.get(checker.name())?.as_str()?,
        _ => return None,
    };
    let script = lexical(&package.join(bin));
    script.is_file().then(|| Installed {
        script,
        version: version_of(&json),
    })
}

fn package_at(package: &str, dir: &Path) -> Option<(PathBuf, Value)> {
    dir.ancestors().find_map(|at| {
        let package = at.join("node_modules").join(package);
        let text = std::fs::read_to_string(package.join("package.json")).ok()?;
        Some((package, serde_json::from_str(&text).ok()?))
    })
}

fn version_of(package: &Value) -> (u32, u32) {
    let version = package.get("version").and_then(Value::as_str);
    let mut parts = version
        .unwrap_or("")
        .split('.')
        .map(|p| p.parse().unwrap_or(0));
    (parts.next().unwrap_or(0), parts.next().unwrap_or(0))
}

/// `path` without its `.` and `..` parts, nothing asked of the disk.
pub fn lexical(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for part in path.components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other),
        }
    }
    out
}

/// The configuration a package is checked with.
fn config_of(dir: &Path) -> Option<PathBuf> {
    ["tsconfig.json", "jsconfig.json"]
        .iter()
        .map(|name| dir.join(name))
        .find(|file| file.is_file())
}

/// A `tsconfig.json`'s text as JSON: its comments and trailing commas
/// blanked.
fn read_jsonc(text: &str) -> Option<Value> {
    let chars: Vec<char> = text.trim_start_matches('\u{feff}').chars().collect();
    let mut out = String::with_capacity(text.len());
    // Where a comma stands that nothing but blanks has followed yet.
    let mut comma: Option<usize> = None;
    let mut i = 0;
    while i < chars.len() {
        match (chars[i], chars.get(i + 1)) {
            ('/', Some('/')) => {
                while i < chars.len() && chars[i] != '\n' {
                    i += 1;
                }
                continue;
            }
            ('/', Some('*')) => {
                i += 2;
                while i < chars.len() && !(chars[i] == '*' && chars.get(i + 1) == Some(&'/')) {
                    i += 1;
                }
                i += 2;
                continue;
            }
            ('"', _) => {
                comma = None;
                out.push('"');
                i += 1;
                while i < chars.len() {
                    out.push(chars[i]);
                    match chars[i] {
                        '\\' => {
                            i += 1;
                            out.extend(chars.get(i));
                        }
                        '"' => break,
                        _ => {}
                    }
                    i += 1;
                }
            }
            (',', _) => {
                comma = Some(out.len());
                out.push(',');
            }
            (c, _) => {
                if matches!(c, '}' | ']') {
                    if let Some(at) = comma.take() {
                        out.replace_range(at..=at, " ");
                    }
                } else if !c.is_whitespace() {
                    comma = None;
                }
                out.push(c);
            }
        }
        i += 1;
    }
    serde_json::from_str(&out).ok()
}

/// The configurations a check of the package in `dir` takes: its own, but
/// not one that only lists `references` (`"files": []` and no `include`,
/// which checks nothing), then every one its references lead to, each once.
/// One that is missing stays in, for the checker to say so.
pub fn configs(dir: &Path) -> Vec<PathBuf> {
    fn visit(file: PathBuf, seen: &mut Vec<PathBuf>, out: &mut Vec<PathBuf>) {
        if seen.contains(&file) {
            return;
        }
        seen.push(file.clone());
        let json = std::fs::read_to_string(&file)
            .ok()
            .and_then(|text| read_jsonc(&text))
            .unwrap_or_default();
        let folder = file.parent().unwrap_or(Path::new("")).to_path_buf();
        let references: Vec<PathBuf> = json
            .get("references")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|r| r.get("path")?.as_str())
            .map(|path| {
                let at = lexical(&folder.join(path));
                // A folder, or the file itself (TypeScript's rule).
                if path.ends_with(".json") {
                    at
                } else {
                    at.join("tsconfig.json")
                }
            })
            .collect();
        let only_references = !references.is_empty()
            && json.get("include").is_none()
            && json
                .get("files")
                .and_then(Value::as_array)
                .is_some_and(Vec::is_empty);
        if !only_references {
            out.push(file);
        }
        for reference in references {
            visit(reference, seen, out);
        }
    }
    let mut out = Vec::new();
    if let Some(own) = config_of(dir) {
        visit(own, &mut Vec::new(), &mut out);
    }
    out
}

/// One check: what the run tab shows of it and `node`'s arguments.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Step {
    line: String,
    args: Vec<String>,
}

/// The check of one configuration (`None`: the checker finds its own) of
/// the package in `dir`; `typescript` is the version `dir` has, `state`
/// the folder of the incremental state.
fn step(
    checker: Checker,
    found: &Installed,
    typescript: (u32, u32),
    config: Option<&Path>,
    dir: &Path,
    state: &Path,
) -> Step {
    let shown = config.map(|c| c.strip_prefix(dir).unwrap_or(c).display().to_string());
    let mut args = vec![found.script.display().to_string()];
    let mut line = checker.name().to_string();
    let mut add = |words: &[&str]| args.extend(words.iter().map(|w| w.to_string()));
    match checker {
        Checker::Tsc | Checker::VueTsc => {
            // `--emitDeclarationOnly` is refused beside `--noEmit`.
            add(&["--noEmit", "--pretty", "false"]);
            add(&["--emitDeclarationOnly", "false"]);
            line.push_str(" --noEmit");
            // TypeScript 3 has no `--noEmit` with `--incremental`, and
            // writes no state under it.
            if typescript.0 >= 4 {
                let key = format!(
                    "{} {}",
                    checker.name(),
                    config.unwrap_or(dir).to_string_lossy()
                );
                let file = format!("{:016x}.tsbuildinfo", crate::jvm::digest(&key));
                let file = state.join(file).display().to_string();
                add(&["--incremental", "true", "--tsBuildInfoFile", &file]);
            }
            if let Some(config) = &shown {
                add(&["-p", config]);
                line.push_str(&format!(" -p {config}"));
            }
        }
        Checker::SvelteCheck => {
            // The form with each finding's code came with 3.4.
            let output = if found.version >= (3, 4) {
                "machine-verbose"
            } else {
                "machine"
            };
            add(&["--output", output]);
            line.push_str(&format!(" --output {output}"));
            if let Some(config) = &shown {
                add(&["--tsconfig", config]);
                line.push_str(&format!(" --tsconfig {config}"));
            }
        }
        // Its hints are printed as warnings, not to be told apart.
        Checker::AstroCheck => {
            add(&["--minimumSeverity", "warning"]);
            line.push_str(" --minimumSeverity warning");
        }
    }
    Step { line, args }
}

/// `node`'s arguments for `steps`, and what the run tab shows.
fn joined(steps: Vec<Step>, more: usize) -> (Vec<String>, String) {
    if let ([one], 0) = (steps.as_slice(), more) {
        return (one.args.clone(), one.line.clone());
    }
    let shown = steps
        .iter()
        .map(|s| s.line.as_str())
        .collect::<Vec<_>>()
        .join("; ");
    let mut args = vec!["-e".to_string(), STEPS.to_string(), "--".to_string()];
    for (ix, step) in steps.into_iter().enumerate() {
        if ix > 0 {
            args.push(NEXT.into());
        }
        args.push(format!("> {}", step.line));
        args.extend(step.args);
    }
    if more > 0 {
        args.push(NEXT.into());
        args.push(format!(
            "{more} more projects not checked (the first {PROJECT_LIMIT} are)"
        ));
    }
    (args, shown)
}

/// The program and arguments of a `weep.web-check` row, with what the run
/// tab shows for it.
pub fn row_command(
    row: &RunConfig,
    root: &Path,
    x: &dyn Fn(&str) -> String,
) -> Result<(String, Vec<String>, String), String> {
    let text = |key: &str| {
        let text = row.rest.get(key).and_then(Value::as_str).map(x);
        text.filter(|t| !t.trim().is_empty())
    };
    let dir = match row.working_dir.as_deref().filter(|d| !d.is_empty()) {
        Some(dir) => lexical(&root.join(x(dir))),
        None => root.to_path_buf(),
    };
    let checker = match text("checker") {
        Some(name) => Checker::from_name(&name).ok_or_else(|| {
            format!(
                "'{}': '{name}' is no checker WEEP runs ({})",
                row.name,
                Checker::ALL.map(Checker::name).join(", ")
            )
        })?,
        None => Checker::of(&dir).ok_or_else(|| {
            format!(
                "'{}': {} has no checker of its own (typescript, vue-tsc, svelte-check or \
                 @astrojs/check listed in its package.json and installed)",
                row.name,
                dir.display()
            )
        })?,
    };
    let found = installed(checker, &dir).ok_or_else(|| {
        let package = checker.package();
        format!(
            "'{}': {package} is not installed in {} (no node_modules/{package} there or above it)",
            row.name,
            dir.display()
        )
    })?;
    let typescript = package_at("typescript", &dir).map_or((0, 0), |(_, json)| version_of(&json));
    let mut configs: Vec<Option<PathBuf>> = match (text("tsconfig"), checker) {
        // It takes the folder's own and says nothing machine-read of it.
        (_, Checker::AstroCheck) => Vec::new(),
        (Some(config), _) => vec![Some(lexical(&dir.join(config)))],
        (None, _) => configs(&dir).into_iter().map(Some).collect(),
    };
    if configs.is_empty() {
        if matches!(checker, Checker::Tsc | Checker::VueTsc) {
            return Err(format!(
                "'{}': no tsconfig.json or jsconfig.json in {}",
                row.name,
                dir.display()
            ));
        }
        configs.push(None);
    }
    let more = configs.len().saturating_sub(PROJECT_LIMIT);
    configs.truncate(PROJECT_LIMIT);
    let state = crate::jvm::cache_folder().join(STATE_DIR);
    let steps = configs
        .iter()
        .map(|c| step(checker, &found, typescript, c.as_deref(), &dir, &state))
        .collect();
    let (args, shown) = joined(steps, more);
    Ok(("node".into(), args, shown))
}

/// The row that checks the package `name` in `dir`.
pub fn check_row(name: &str, checker: Checker, dir: &Path) -> Value {
    json!({
        "name": format!("Check {name}"),
        "type": TYPE,
        "checker": checker.name(),
        "workingDir": dir.display().to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(root: &Path, file: &str, text: &str) {
        let path = root.join(file);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    fn install(root: &Path, checker: Checker, version: &str) {
        let package = format!("node_modules/{}", checker.package());
        let bin = json!({"version": version, "bin": {checker.name(): "./bin/run.js"}});
        write(root, &format!("{package}/package.json"), &bin.to_string());
        write(root, &format!("{package}/bin/run.js"), "");
    }

    fn command(dir: &Path, more: Value) -> Result<crate::Command, String> {
        let mut row = json!({"name": "c", "type": TYPE, "workingDir": dir.display().to_string()});
        for (k, v) in more.as_object().unwrap() {
            row[k] = v.clone();
        }
        let row: RunConfig = serde_json::from_value(row).unwrap();
        row.command(Path::new("/elsewhere"), None)
    }

    #[test]
    fn a_tsconfig_reads_with_its_comments_and_commas() {
        let text =
            "\u{feff}// a\n{ /* b, */ \"a\": \"x // y, ]\", \"b\\\"\": [1, 2, /* c */ ],\n}\n";
        assert_eq!(
            read_jsonc(text),
            Some(json!({"a": "x // y, ]", "b\"": [1, 2]}))
        );
        for bad in ["{", "{\"a", "/*", "\"\\", "{\"a\": 1,,}"] {
            assert_eq!(read_jsonc(bad), None, "{bad}");
        }
    }

    #[test]
    fn only_a_checker_the_project_lists_and_has_is_chosen() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        assert_eq!(Checker::of(root), None);
        // Installed for another tool, not the project's choice.
        write(root, "tsconfig.json", "{}");
        install(root, Checker::Tsc, "6.0.3");
        write(root, "package.json", r#"{"dependencies": {"x": "1"}}"#);
        assert_eq!(Checker::of(root), None);
        write(
            root,
            "package.json",
            r#"{"devDependencies": {"typescript": "6", "vue-tsc": "3"}}"#,
        );
        assert_eq!(Checker::of(root), Some(Checker::Tsc));
        // A member: the monorepo's tool, but only with a tsconfig of its
        // own.
        write(
            root,
            "app/package.json",
            r#"{"dependencies": {"vue": "3"}}"#,
        );
        assert_eq!(Checker::of(&root.join("app")), None);
        write(root, "app/jsconfig.json", "{}");
        // Listed and not installed: what is installed serves.
        assert_eq!(Checker::of(&root.join("app")), Some(Checker::Tsc));
        install(root, Checker::VueTsc, "3.4.5");
        assert_eq!(Checker::of(&root.join("app")), Some(Checker::VueTsc));
        // Svelte's needs no tsconfig; the package's own framework goes
        // before one listed above it.
        write(
            root,
            "app/one/package.json",
            r#"{"devDependencies": {"svelte": "5", "svelte-check": "4"}}"#,
        );
        install(&root.join("app/one"), Checker::SvelteCheck, "4.0.0");
        assert_eq!(
            Checker::of(&root.join("app/one")),
            Some(Checker::SvelteCheck)
        );
        for checker in Checker::ALL {
            assert_eq!(Checker::from_name(checker.name()), Some(checker));
        }
    }

    #[test]
    fn references_lead_to_every_project_once() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        assert!(configs(root).is_empty());
        write(
            root,
            "tsconfig.json",
            "{\n  // Vite's\n  \"files\": [],\n  \"references\": [{ \"path\": \"./tsconfig.app.json\" }, { \"path\": \"./lib\" },],\n}",
        );
        write(root, "tsconfig.app.json", r#"{"include": ["src"]}"#);
        // It has files of its own, and a circle back.
        write(
            root,
            "lib/tsconfig.json",
            r#"{"references": [{"path": "../tsconfig.app.json"}, {"path": ".."}, {"path": "../gone"}]}"#,
        );
        let rel: Vec<PathBuf> = configs(root)
            .iter()
            .map(|c| c.strip_prefix(root).unwrap().to_path_buf())
            .collect();
        assert_eq!(
            rel,
            [
                "tsconfig.app.json",
                "lib/tsconfig.json",
                "gone/tsconfig.json"
            ]
            .map(PathBuf::from)
        );
    }

    #[test]
    fn a_row_runs_the_projects_own_script_under_node() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let error = command(root, json!({"checker": "eslint"})).unwrap_err();
        assert!(error.contains("eslint") && error.contains("vue-tsc"));
        assert!(command(root, json!({})).unwrap_err().contains("no checker"));
        let error = command(root, json!({"checker": "tsc"})).unwrap_err();
        assert!(error.contains("node_modules/typescript"), "{error}");
        install(root, Checker::Tsc, "5.4.5");
        let error = command(root, json!({"checker": "tsc"})).unwrap_err();
        assert!(error.contains("no tsconfig.json"), "{error}");
        write(root, "tsconfig.json", r#"{"compilerOptions": {}}"#);
        let one = command(root, json!({"checker": "tsc"})).unwrap();
        assert_eq!((one.program.as_str(), one.cwd.as_path()), ("node", root));
        assert_eq!(one.display, "tsc --noEmit -p tsconfig.json");
        assert!(Path::new(&one.args[0]).ends_with("node_modules/typescript/bin/run.js"));
        let at = |c: &crate::Command, word: &str| c.args.iter().position(|a| a == word);
        // No option that writes, its state outside the project.
        assert!(at(&one, "--noEmit").is_some() && at(&one, "-b").is_none());
        let state = &one.args[at(&one, "--tsBuildInfoFile").unwrap() + 1];
        assert!(state.contains(STATE_DIR) && !Path::new(state).starts_with(root));
        // TypeScript 3 takes no state under `--noEmit`.
        install(root, Checker::Tsc, "3.9.10");
        let old = command(root, json!({"checker": "tsc"})).unwrap();
        assert!(at(&old, "--incremental").is_none());

        // Several projects: one process, each with its own state.
        write(
            root,
            "tsconfig.json",
            r#"{"files": [], "references": [{"path": "a"}, {"path": "b"}]}"#,
        );
        install(root, Checker::Tsc, "7.1.2");
        let both = command(root, json!({"checker": "tsc"})).unwrap();
        assert_eq!(both.args[..3], ["-e", STEPS, "--"]);
        assert!(STEPS.contains(NEXT));
        assert_eq!(both.args.iter().filter(|a| *a == NEXT).count(), 1);
        assert_eq!(both.display.matches("tsc --noEmit -p ").count(), 2);
        let named = command(
            root,
            json!({"checker": "tsc", "tsconfig": "a/tsconfig.json"}),
        );
        assert_eq!(named.unwrap().args[1], "--noEmit");

        // Svelte's two machine forms, by version.
        std::fs::remove_file(root.join("tsconfig.json")).unwrap();
        for (version, output) in [("3.3.0", "machine"), ("4.8.2", "machine-verbose")] {
            install(root, Checker::SvelteCheck, version);
            let c = command(root, json!({"checker": "svelte-check"})).unwrap();
            assert_eq!(c.args[1..], ["--output", output]);
        }
    }

    #[test]
    fn too_many_projects_are_said() {
        let step = Step {
            line: "tsc".into(),
            args: vec!["tsc.js".into()],
        };
        let (args, shown) = joined(vec![step], 3);
        assert_eq!(shown, "tsc");
        assert!(args.last().unwrap().starts_with("3 more projects"));
    }
}
