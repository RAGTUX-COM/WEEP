//! Go's coverage for the common Coverage tool (`docs/go.md`, "Rung 3:
//! tests"): `go test -coverprofile`, its profile read into the tool's
//! neutral shape (`weep_cargo::build::Coverage`), per file and line.
//!
//! The profile's text format (Go 1.26.10, `-covermode=atomic`):
//!
//! ```text
//! mode: atomic
//! example.com/shapes/geo/area.go:4.25,5.20 1 5
//! example.com/shapes/geo/area.go:5.20,7.3 1 0
//! ```
//!
//! a block a line: the file by its package's import path, the block from
//! `line.column` to `line.column`, its statements, how often it ran. With
//! `-coverpkg` each package's test binary writes every package's blocks,
//! so one block comes once per binary: their counts are added. A line has
//! the most any block on it ran; one where a block ran and another did
//! not (an `if`'s line whose body never ran) is partial. Blocks of no
//! statement are no code. An import path is mapped to its file through
//! the modules of the folder the run was in (`go.work`'s, else `go.mod`'s,
//! [`crate::go_test::modules_of`]); a file of no module here is left out.
//!
//! [`COVERER`] is what a build tool of Go hands the Coverage tool. The
//! run is the user's click: it keeps the user's own Go environment, but
//! no Go toolchain is downloaded (`GOTOOLCHAIN=local`).

use crate::go_test::{self, Module};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use weep_cargo::build::{Coverage, Coverer, FileHits, LineHits};

/// One block of a profile.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Block {
    /// The file as the profile names it: `<import path>/<file>`.
    pub file: String,
    /// 1-based lines and columns.
    pub start: (u32, u32),
    pub end: (u32, u32),
    pub statements: u32,
    pub count: u64,
}

/// A profile's mode (`set`, `count`, `atomic`) and its blocks, in order;
/// a line not of the format is skipped.
pub fn parse_profile(text: &str) -> (Option<String>, Vec<Block>) {
    let mut mode = None;
    let mut blocks = Vec::new();
    for line in text.lines() {
        if let Some(m) = line.strip_prefix("mode: ") {
            mode.get_or_insert_with(|| m.trim().to_string());
            continue;
        }
        if let Some(block) = block(line) {
            blocks.push(block);
        }
    }
    (mode, blocks)
}

fn block(line: &str) -> Option<Block> {
    let mut words = line.trim().rsplitn(3, ' ');
    let count = words.next()?.parse().ok()?;
    let statements = words.next()?.parse().ok()?;
    let place = words.next()?;
    let (file, range) = place.rsplit_once(':')?;
    let (start, end) = range.split_once(',')?;
    let pair = |text: &str| -> Option<(u32, u32)> {
        let (line, column) = text.split_once('.')?;
        Some((line.parse().ok()?, column.parse().ok()?))
    };
    Some(Block {
        file: file.to_string(),
        start: pair(start)?,
        end: pair(end)?,
        statements,
        count,
    })
}

/// The file of a profile's `<import path>/<file>` among `modules`.
pub fn file_of(modules: &[Module], name: &str) -> Option<PathBuf> {
    let (package, file) = name.rsplit_once('/')?;
    let path = go_test::package_dir(modules, package)?.join(file);
    path.is_file().then_some(path)
}

/// A profile's blocks as lines with hits, per file of `modules` (in path
/// order): blocks met more than once added up, a line taking the most any
/// block on it ran, partial where another block on it never ran.
pub fn file_hits(blocks: &[Block], modules: &[Module]) -> Vec<FileHits> {
    // A block's file and its two places.
    type Place<'a> = (&'a str, (u32, u32), (u32, u32));
    // The same block from each test binary: one, its counts added.
    let mut merged: BTreeMap<Place, u64> = BTreeMap::new();
    for b in blocks.iter().filter(|b| b.statements > 0) {
        *merged.entry((&b.file, b.start, b.end)).or_default() += b.count;
    }
    // Per file: per 0-based line, the most it ran and whether a block on
    // it never ran.
    let mut lines: BTreeMap<&str, BTreeMap<usize, (u64, bool)>> = BTreeMap::new();
    for ((file, start, end), count) in merged {
        let per = lines.entry(file).or_default();
        for line in start.0..=end.0.max(start.0) {
            let entry = per.entry(line as usize - 1).or_insert((0, false));
            entry.0 = entry.0.max(count);
            entry.1 |= count == 0;
        }
    }
    let mut out: Vec<FileHits> = lines
        .into_iter()
        .filter_map(|(name, per)| {
            Some(FileHits {
                path: file_of(modules, name)?,
                lines: per
                    .into_iter()
                    .map(|(line, (hits, missed))| LineHits {
                        line,
                        hits,
                        partial: hits > 0 && missed,
                    })
                    .collect(),
            })
        })
        .collect();
    out.sort_by(|a, b| a.path.cmp(&b.path));
    out
}

/// What a coverage run passes on from a `go-test` row: its packages, its
/// pattern and its test flags (`go_test::test_line`'s, without `test`);
/// `None` for a row of another type. The row's `workingDir` is where the
/// tool's project stands, not an argument.
fn row_args(row: &serde_json::Value) -> Option<Vec<String>> {
    let config: crate::RunConfig = serde_json::from_value(row.clone()).ok()?;
    if !go_test::is_row(&config.kind) {
        return None;
    }
    let line = go_test::test_line(&config, &|s| s.to_string());
    Some(line.args.into_iter().skip(1).collect())
}

/// The arguments of a coverage run of `args` (a `go test` line's, without
/// `test`) into the profile `out`: atomic counts (which `-race` needs as
/// well), every package of the folder's module measured
/// (`-coverpkg=./...`), each unless the user's own arguments set it.
pub fn cover_args(args: &[String], out: &Path) -> Vec<String> {
    let has = |flag: &str| {
        args.iter()
            .take_while(|a| *a != "-args")
            .any(|a| a == flag || a.starts_with(&format!("{flag}=")))
    };
    let mut line = vec!["test".to_string()];
    line.push(format!("-coverprofile={}", out.display()));
    if !has("-covermode") {
        line.push("-covermode=atomic".into());
    }
    if !has("-coverpkg") {
        line.push("-coverpkg=./...".into());
    }
    line.extend(args.iter().cloned());
    line
}

/// The last lines of a run's output, for what the tool says.
fn last_words(text: &str) -> String {
    let lines: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).collect();
    lines[lines.len().saturating_sub(6)..].join("\n")
}

/// What a failed coverage run says of its tests: `go test`'s `--- FAIL:`
/// and `FAIL <package>` lines, else its last lines.
pub fn failed_words(text: &str) -> String {
    let lines: Vec<&str> = text
        .lines()
        .map(str::trim)
        .filter(|l| l.starts_with("--- FAIL: ") || l.starts_with("FAIL\t"))
        .collect();
    if lines.is_empty() {
        last_words(text)
    } else {
        lines.join("\n")
    }
}

/// A scratch file name for one run's profile.
fn profile_path() -> PathBuf {
    use std::sync::atomic::{AtomicUsize, Ordering};
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    std::env::temp_dir().join(format!(
        "weep-gocover-{}-{}.out",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ))
}

/// Runs `go test` under coverage in `root` with `args` and reads its
/// profile. Blocking. The tests failing still gives the lines that ran.
pub fn cover(root: &Path, _output: Option<&Path>, args: &[String]) -> Result<Coverage, String> {
    let modules = go_test::modules_of(root);
    if modules.is_empty() {
        return Err(format!("No go.mod at or above {}", root.display()));
    }
    let profile = profile_path();
    // The workspace's chosen Go SDK, through the toolchain's resolver as
    // every run's `go`.
    let args = in_workspace_root(root, &modules, cover_args(args, &profile));
    let mut command = weep_toolchain::command(crate::go::PROGRAM, &args, root);
    command.current_dir(root).stdin(std::process::Stdio::null());
    for (key, value) in crate::go::environment() {
        command.env(key, value);
    }
    // No console window on Windows, as every process WEEP starts.
    weep_toolchain::no_window(&mut command);
    let output = command
        .output()
        .map_err(|e| format!("{}: {e}", crate::go::PROGRAM))?;
    let text = std::fs::read_to_string(&profile);
    let _ = std::fs::remove_file(&profile);
    let said = format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let Ok(text) = text else {
        return Err(format!(
            "go test wrote no coverage profile:\n{}",
            last_words(&said)
        ));
    };
    let (_, blocks) = parse_profile(&text);
    let files = file_hits(&blocks, &modules);
    // Nothing measured and the run failed (a package that did not build):
    // `go test`'s words, not an empty table.
    if files.is_empty() && !output.status.success() {
        return Err(format!("go test measured nothing:\n{}", last_words(&said)));
    }
    Ok(Coverage {
        files,
        through: "go test -coverprofile".into(),
        tests_failed: (!output.status.success()).then(|| failed_words(&said)),
    })
}

/// A coverage line run in a `go.work`'s folder that is no module's: there
/// `./...` names no package ("directory prefix . does not contain modules
/// listed in go.work", Go 1.26.10), so it becomes each used module's
/// (`./app/...`, `./geo/...`), in the patterns and in `-coverpkg`. Any
/// other folder's line is left as it is.
pub fn in_workspace_root(root: &Path, modules: &[Module], line: Vec<String>) -> Vec<String> {
    if root.join("go.mod").is_file() || !root.join("go.work").is_file() {
        return line;
    }
    let each: Vec<String> = modules
        .iter()
        .filter_map(|m| m.dir.strip_prefix(root).ok())
        .map(
            |rel| match go_test::package_arg(&root.join(rel), root).as_str() {
                "." => "./...".to_string(),
                arg => format!("{arg}/..."),
            },
        )
        .collect();
    if each.is_empty() {
        return line;
    }
    line.into_iter()
        .flat_map(|arg| match arg.as_str() {
            "./..." => each.clone(),
            "-coverpkg=./..." => vec![format!("-coverpkg={}", each.join(","))],
            _ => vec![arg],
        })
        .collect()
}

/// How a build tool of Go runs tests under coverage: a `go-test` row's
/// packages and pattern, else every package of the module.
pub const COVERER: Coverer = Coverer {
    args: row_args,
    all: ("all the module's tests", &["./..."]),
    run: cover,
};
