//! The Go pack's rung 2 (`docs/go.md`, "Rung 2: run"): Fleet's `go` rows
//! as `go run` command lines, the main packages of a workspace, the row a
//! run icon on `func main` starts and the rows offered for each main
//! package.
//!
//! Fleet's `go` type (its `documentation.yaml`): `buildParams` "Build flags
//! and a file, a directory, or a list of packages to build", `goExecPath`
//! "Path to go executable", `runParams` "Application command line
//! parameters". A row runs `go run <buildParams> <runParams>` in its
//! `workingDir` (else the workspace's root); `buildParams` and `runParams`
//! are strings of words split as a shell would (quotes kept together,
//! `node::split_words`). Where `buildParams` names no target (empty, or
//! flags alone), `.` is put after it: the package of the folder the row
//! runs in. [`split_build`] is the one reader of `buildParams` for the
//! run, the debugger (`go_debug.rs`) and the Tests tool: a flag `go build`
//! documents as taking a value (`-tags x`, `-ldflags "-s -w"`) takes the
//! next word as that value, never as a target.
//!
//! A run is the user's act (the lead's decision of 2026-12-22, `docs/go.md`
//! "Decisions"): it keeps the user's own `GOPROXY` and `GOFLAGS`, so `go`
//! may fetch what the module needs as the user's own `go run` would, but
//! never a toolchain: [`environment`] sets `GOTOOLCHAIN=local` under the
//! row's own variables, which win.

use crate::config::RunConfig;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

/// Fleet's run.json type for a Go program.
pub const RUN: &str = "go";
/// The program a row runs where it names no `goExecPath`: the workspace's
/// toolchain's `go` (`weep_toolchain`'s resolver).
pub const PROGRAM: &str = "go";

/// Whether rows of this `"type"` are this module's.
pub fn is_row(kind: &str) -> bool {
    kind == RUN
}

/// What a row runs.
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

/// `go build`'s flags that take their value as the next word when written
/// without `=` (`go help build`, Go 1.26.10; `-buildvcs` is no such flag:
/// `go build -buildvcs false` takes `false` for a package, checked).
pub const BUILD_VALUE_FLAGS: &[&str] = &[
    "C",
    "o",
    "p",
    "asmflags",
    "buildmode",
    "compiler",
    "covermode",
    "coverpkg",
    "gccgoflags",
    "gcflags",
    "installsuffix",
    "ldflags",
    "mod",
    "modfile",
    "overlay",
    "pgo",
    "pkgdir",
    "tags",
    "toolexec",
];

/// `go test`'s flags that the test binary takes as `-test.<name>` (`go help
/// testflag`, Go 1.26.10).
pub const TEST_BINARY_FLAGS: &[&str] = &[
    "bench",
    "benchmem",
    "benchtime",
    "blockprofile",
    "blockprofilerate",
    "count",
    "coverprofile",
    "cpu",
    "cpuprofile",
    "failfast",
    "fullpath",
    "fuzz",
    "fuzzminimizetime",
    "fuzztime",
    "list",
    "memprofile",
    "memprofilerate",
    "mutexprofile",
    "mutexprofilefraction",
    "outputdir",
    "parallel",
    "run",
    "short",
    "shuffle",
    "skip",
    "timeout",
    "trace",
    "v",
];

/// The flags of `go test` (its own, `-exec` and `-vet`, and the test
/// binary's) that take the next word as their value.
const TEST_VALUE_FLAGS: &[&str] = &[
    "exec",
    "vet",
    "bench",
    "benchtime",
    "blockprofile",
    "blockprofilerate",
    "count",
    "coverprofile",
    "cpu",
    "cpuprofile",
    "fuzz",
    "fuzzminimizetime",
    "fuzztime",
    "list",
    "memprofile",
    "memprofilerate",
    "mutexprofile",
    "mutexprofilefraction",
    "outputdir",
    "parallel",
    "run",
    "shuffle",
    "skip",
    "timeout",
    "trace",
];

/// A flag's bare name: no leading `-` or `--`, no `=value`, and (`test`)
/// no `test.` prefix. `None` for a word that is no flag (`-` alone is
/// standard input's name, no flag).
pub fn flag_name(word: &str, test: bool) -> Option<&str> {
    let bare = word.strip_prefix('-')?;
    let bare = bare.strip_prefix('-').unwrap_or(bare);
    let bare = bare.split_once('=').map_or(bare, |(n, _)| n);
    let bare = if test {
        bare.strip_prefix("test.").unwrap_or(bare)
    } else {
        bare
    };
    (!bare.is_empty()).then_some(bare)
}

/// Whether the flag word `word` takes the next word as its value: written
/// without `=`, and a build flag that takes one ([`BUILD_VALUE_FLAGS`]),
/// or with `test` one of `go test`'s.
pub fn takes_value(word: &str, test: bool) -> bool {
    if word.contains('=') {
        return false;
    }
    flag_name(word, test).is_some_and(|name| {
        // `-exec xprog` is `go run`'s and `go test`'s own.
        BUILD_VALUE_FLAGS.contains(&name)
            || name == "exec"
            || (test && TEST_VALUE_FLAGS.contains(&name))
    })
}

/// `buildParams` read: its flags, each with its value where the value is
/// the next word, and its targets (files, folders, packages).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Build {
    pub flags: Vec<Vec<String>>,
    pub targets: Vec<String>,
}

impl Build {
    /// The flags' words in order, without those named in `drop` (with
    /// their values).
    pub fn flag_words(&self, drop: &[&str]) -> Vec<String> {
        self.flags
            .iter()
            .filter(|f| !flag_name(&f[0], false).is_some_and(|n| drop.contains(&n)))
            .flatten()
            .cloned()
            .collect()
    }
}

/// `buildParams`' words as `go build` reads them: a word starting with `-`
/// is a flag, its value the next word where it takes one
/// ([`takes_value`]); the first word that is no flag and every word after
/// it, or every word after `--`, a target.
pub fn split_build(words: &[String]) -> Build {
    let mut out = Build::default();
    let mut words = words.iter();
    while let Some(word) = words.next() {
        if word == "--" {
            out.targets.extend(words.by_ref().cloned());
            break;
        }
        if flag_name(word, false).is_none() {
            out.targets.push(word.clone());
            out.targets.extend(words.by_ref().cloned());
            break;
        }
        let mut flag = vec![word.clone()];
        if takes_value(word, false) {
            flag.extend(words.next().cloned());
        }
        out.flags.push(flag);
    }
    out
}

/// A `go-test` row's `testRunParams` as the test binary takes them: `go
/// test`'s own flags (`-v`, `-count=1`, `-run X`) spelled `-test.<name>`;
/// anything else (the tests' own flags) as it is.
pub fn test_binary_args(words: &[String]) -> Vec<String> {
    words
        .iter()
        .map(|word| match flag_name(word, false) {
            Some(name) if TEST_BINARY_FLAGS.contains(&name) => {
                let name = word.trim_start_matches('-');
                format!("-test.{name}")
            }
            _ => word.clone(),
        })
        .collect()
}

/// `buildParams`' words with a target: `.` after them where they name
/// none (empty, or flags alone).
pub fn build_words(params: Option<&str>) -> Vec<String> {
    let mut words = params.map(crate::node::split_words).unwrap_or_default();
    if split_build(&words).targets.is_empty() {
        words.push(".".into());
    }
    words
}

/// The command line of a `go` row: `go run <buildParams> <runParams>`.
pub fn row_line(row: &RunConfig, _root: &Path, x: &dyn Fn(&str) -> String) -> Result<Line, String> {
    let program = text(row, "goExecPath", x).unwrap_or_else(|| PROGRAM.to_string());
    let mut args = vec!["run".to_string()];
    args.extend(build_words(text(row, "buildParams", x).as_deref()));
    if let Some(params) = text(row, "runParams", x) {
        args.extend(crate::node::split_words(&params));
    }
    Ok(Line { program, args })
}

/// The variables every Go process the user starts gets, under the row's
/// own: no toolchain switched to and downloaded (`docs/go.md`, "The
/// network").
pub fn environment() -> Vec<(String, String)> {
    weep_toolchain::go::user_environment()
}

/// The folder a row's program builds: its target (the last of
/// `buildParams`' words, `.` where none) under the folder it runs in; a
/// `.go` file's folder for a file. `None` for an import path that is no
/// folder (`example.com/m/cmd/app`) or a pattern (`./...`).
pub fn package_dir(row: &RunConfig, root: &Path) -> Option<PathBuf> {
    let same = |s: &str| s.to_string();
    let cwd = match row.working_dir.as_deref().filter(|d| !d.is_empty()) {
        Some(dir) if Path::new(dir).is_absolute() => PathBuf::from(dir),
        Some(dir) => root.join(dir),
        None => root.to_path_buf(),
    };
    let words = build_words(text(row, "buildParams", &same).as_deref());
    let target = split_build(&words).targets.pop()?;
    let target = target.as_str();
    if target.contains("...") {
        return None;
    }
    let folder_or_file =
        target.starts_with('.') || Path::new(target).is_absolute() || target.ends_with(".go");
    if !folder_or_file {
        return None;
    }
    let path = cwd.join(target);
    let dir = if target.ends_with(".go") {
        path.parent()?.to_path_buf()
    } else {
        path
    };
    Some(normal(&dir))
}

/// `path` without its `.` parts and with each `..` taking its parent away
/// (the files need not exist).
fn normal(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for part in path.components() {
        match part {
            std::path::Component::CurDir => {}
            std::path::Component::ParentDir => {
                out.pop();
            }
            other => out.push(other),
        }
    }
    out
}

// ---- a file's package ------------------------------------------------------------

/// What the start of a Go file says: its package's name, and whether a
/// `//go:build ignore` line (or `// +build ignore`) keeps it out of every
/// build, as a generator run by `go run gen.go` is kept.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Head {
    pub package: String,
    pub ignored: bool,
}

/// Reads the comments and blank lines before a file's `package` clause and
/// the clause. `None` where the text has no clause before other code.
pub fn head(text: &str) -> Option<Head> {
    let mut ignored = false;
    let mut rest = text.strip_prefix('\u{feff}').unwrap_or(text);
    loop {
        rest = rest.trim_start();
        if let Some(after) = rest.strip_prefix("//") {
            let (line, more) = after.split_once('\n').unwrap_or((after, ""));
            let line = line.trim();
            if let Some(expr) = line.strip_prefix("go:build") {
                ignored |= expr
                    .split(|c: char| !c.is_alphanumeric() && c != '_')
                    .any(|w| w == "ignore")
                    && !expr.contains('!');
            } else if let Some(expr) = line.strip_prefix("+build") {
                ignored |= expr.split_whitespace().any(|w| w == "ignore");
            }
            rest = more;
        } else if let Some(after) = rest.strip_prefix("/*") {
            rest = after.split_once("*/").map(|(_, more)| more).unwrap_or("");
        } else {
            break;
        }
    }
    let after = rest.strip_prefix("package")?;
    if !after.starts_with(char::is_whitespace) {
        return None;
    }
    let name: String = after
        .trim_start()
        .chars()
        .take_while(|c| c.is_alphanumeric() || *c == '_')
        .collect();
    (!name.is_empty()).then_some(Head {
        package: name,
        ignored,
    })
}

/// Whether the `go` command leaves a folder of this name out of `./...`
/// and of every package (`testdata`, `vendor` where modules are, a name
/// starting with `.` or `_`).
pub fn skipped_folder(name: &str) -> bool {
    name == "testdata" || name == "vendor" || name.starts_with('.') || name.starts_with('_')
}

/// A file a package builds from: a `.go` file that is no test's.
fn source_file(name: &str) -> bool {
    name.ends_with(".go") && !name.ends_with("_test.go") && !name.starts_with(['.', '_'])
}

/// The module's path a `go.mod`'s text declares (its `module` line;
/// [`crate::go_test::module_path`]).
pub fn module_path(text: &str) -> Option<String> {
    crate::go_test::module_path(text)
}

/// The module holding the folder `dir`: the nearest folder from `dir` up
/// that holds a `go.mod`, looked for up to the file system's root (a
/// workspace may be a folder inside a module).
pub fn module_of(dir: &Path) -> Option<PathBuf> {
    dir.ancestors()
        .find(|d| d.join("go.mod").is_file())
        .map(Path::to_path_buf)
}

/// A main package of a workspace: a folder whose files say `package main`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MainPackage {
    /// Its folder.
    pub dir: PathBuf,
    /// The folder of its module's `go.mod`, where it has one.
    pub module: Option<PathBuf>,
    /// What a row calls it: its folder's name, the module's last path
    /// element for the module's own folder.
    pub name: String,
}

/// The main packages among a workspace's files (`files` relative to
/// `root`, as the file index has them), by folder, in the folders' order:
/// a folder is one where a source file of it, not kept out by `//go:build
/// ignore`, says `package main` (the first such file read decides; a test
/// file never does). Folders the `go` command skips are skipped. Reads the
/// files' first lines; starts nothing.
pub fn main_packages(root: &Path, files: &[&str]) -> Vec<MainPackage> {
    let mut folders: Vec<(&Path, Vec<&str>)> = Vec::new();
    for file in files {
        let path = Path::new(file);
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if !source_file(name) {
            continue;
        }
        let dir = path.parent().unwrap_or(Path::new(""));
        let skipped = dir
            .components()
            .any(|c| c.as_os_str().to_str().is_some_and(skipped_folder));
        if skipped {
            continue;
        }
        match folders.iter_mut().find(|(d, _)| *d == dir) {
            Some((_, names)) => names.push(file),
            None => folders.push((dir, vec![file])),
        }
    }
    folders.sort_by(|a, b| a.0.cmp(b.0));
    let mut out = Vec::new();
    for (dir, names) in folders {
        let is_main = names.iter().find_map(|file| {
            let text = read_head(&root.join(file))?;
            let head = head(&text)?;
            (!head.ignored).then_some(head.package == "main")
        });
        if is_main != Some(true) {
            continue;
        }
        let dir = root.join(dir);
        let module = module_of(&dir);
        let name = package_name(&dir, module.as_deref());
        out.push(MainPackage { dir, module, name });
    }
    out
}

/// A file's first 4 KB, where its package clause is.
fn read_head(path: &Path) -> Option<String> {
    use std::io::Read;
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .ok()?
        .take(4096)
        .read_to_end(&mut bytes)
        .ok()?;
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

/// What a row calls the main package in `dir`.
fn package_name(dir: &Path, module: Option<&Path>) -> String {
    let own = || {
        dir.file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "main".into())
    };
    match module {
        Some(module) if module == dir => std::fs::read_to_string(module.join("go.mod"))
            .ok()
            .and_then(|t| module_path(&t))
            .and_then(|p| p.rsplit('/').next().map(str::to_string))
            .unwrap_or_else(own),
        _ => own(),
    }
}

/// `path` relative to `root` with `/` between its parts where it is below
/// it, else whole.
fn relative(path: &Path, root: &Path) -> String {
    crate::dotnet::relative(path, root)
}

/// The `go` row that runs the main package in `dir`: run in its module's
/// folder (relative to the workspace's root where it is below it), the
/// package named from there (`./cmd/app`, `.` for the module's own
/// folder); a package in no module runs from its own folder.
pub fn package_row(name: &str, dir: &Path, module: Option<&Path>, root: &Path) -> Value {
    let cwd = module.unwrap_or(dir);
    let target = match dir.strip_prefix(cwd) {
        Ok(rest) if rest.as_os_str().is_empty() => ".".to_string(),
        Ok(_) => format!("./{}", relative(dir, cwd)),
        Err(_) => ".".to_string(),
    };
    let mut row = json!({"type": RUN, "name": name, "buildParams": target});
    let working = relative(cwd, root);
    if !working.is_empty() {
        row["workingDir"] = working.into();
    }
    row
}

/// What a run icon on `func main` in the file at `file` starts: its
/// package's `go` row ([`package_row`]); a file in no module runs alone
/// (`go run main.go`, which builds the one file). Reads the module's
/// `go.mod`; starts nothing.
pub fn launch_of(file: &Path, root: &Path) -> Option<Value> {
    if !file.extension().is_some_and(|e| e == "go") {
        return None;
    }
    let dir = file.parent()?;
    match module_of(dir) {
        Some(module) => {
            let name = package_name(dir, Some(&module));
            Some(package_row(&name, dir, Some(&module), root))
        }
        None => {
            let name = file.file_stem()?.to_string_lossy().into_owned();
            let mut row = json!({
                "type": RUN,
                "name": name,
                "buildParams": file.file_name()?.to_string_lossy(),
            });
            let working = relative(dir, root);
            if !working.is_empty() {
                row["workingDir"] = working.into();
            }
            Some(row)
        }
    }
}

/// A `//go:generate` line of a Go file's text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Generate {
    /// The chars of the directive's own word, `//go:generate`.
    pub word: std::ops::Range<usize>,
    /// The whole line as `go generate` matches `-run` against it: without
    /// its trailing blanks and line end.
    pub line: String,
    /// What it runs: the line after the directive's word.
    pub command: String,
}

/// The directive `go generate` looks for at a line's very start, followed
/// by a blank or a tab (`go help generate`; a line scan, no parsing: one
/// inside a raw string counts for `go generate` too).
const GENERATE: &str = "//go:generate";

/// The `//go:generate` lines of `text`, in order, as `go generate` finds
/// them. One with nothing to run is left out.
pub fn generate_lines(text: &str) -> Vec<Generate> {
    let mut out = Vec::new();
    let mut at = 0;
    for raw in text.split_inclusive('\n') {
        let start = at;
        at += raw.chars().count();
        let Some(rest) = raw.strip_prefix(GENERATE) else {
            continue;
        };
        if !rest.starts_with([' ', '\t']) {
            continue;
        }
        let line = raw
            .trim_end_matches(['\n', '\r'])
            .trim_end_matches([' ', '\t']);
        let command = line[GENERATE.len()..].trim();
        if command.is_empty() {
            continue;
        }
        out.push(Generate {
            word: start..start + GENERATE.len(),
            line: line.to_string(),
            command: command.to_string(),
        });
    }
    out
}

/// What a run icon on a `//go:generate` line of `file` starts: a
/// `command` row of `go generate -run <the line, anchored and quoted>
/// <file>` in the file's folder, so that line alone runs (two lines of the
/// same text run both), under the user's own Go environment with
/// `GOTOOLCHAIN=local` ([`environment`]): the click is the asking, as a
/// run's. The directive's command is the user's own text; `go generate`
/// starts it, with `$GOFILE`, `$GOPACKAGE` and the rest set.
pub fn generate_row(file: &Path, root: &Path, generate: &Generate) -> Option<Value> {
    let dir = file.parent()?;
    let name = file.file_name()?.to_string_lossy().into_owned();
    let mut env = serde_json::Map::new();
    for (k, v) in environment() {
        env.insert(k, v.into());
    }
    let pattern = format!("^{}$", crate::go_test::quote_meta(&generate.line));
    let mut row = json!({
        "type": "command",
        "name": format!("go generate: {}", generate.command),
        "program": PROGRAM,
        "args": ["generate", "-run", pattern, name],
        "environment": env,
    });
    let working = relative(dir, root);
    if !working.is_empty() {
        row["workingDir"] = working.into();
    }
    Some(row)
}

/// The rows offered for a workspace's main packages ([`main_packages`]):
/// a `go` row each, by its name (its folder relative to the root where two
/// share one), for those no `go` row of `existing` (run.json's) builds.
/// Nothing is written: a row goes into run.json when the user edits it.
pub fn offered_rows(root: &Path, files: &[&str], existing: &[RunConfig]) -> Vec<RunConfig> {
    let found = main_packages(root, files);
    let built: Vec<PathBuf> = existing
        .iter()
        .filter(|row| is_row(&row.kind))
        .filter_map(|row| package_dir(row, root))
        .collect();
    let names: Vec<&str> = found.iter().map(|p| p.name.as_str()).collect();
    found
        .iter()
        .filter(|p| !built.contains(&normal(&p.dir)))
        .filter_map(|p| {
            let shared = names.iter().filter(|n| **n == p.name).count() > 1;
            let name = if shared {
                relative(&p.dir, root)
            } else {
                p.name.clone()
            };
            if existing.iter().any(|row| row.name == name) {
                return None;
            }
            serde_json::from_value(package_row(&name, &p.dir, p.module.as_deref(), root)).ok()
        })
        .collect()
}

#[cfg(test)]
mod tests;
