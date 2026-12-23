//! The Go pack's rung 5 (`docs/go.md`, "Rung 5: the build tool and
//! `go.mod` help"): `go.mod` and `go.work` for the common tools, free of
//! gpui, as `weep-npm` is for `package.json` and `weep-pyproject` for
//! `pyproject.toml`.
//!
//! - [`modfile`]: WEEP's own reader of the `go.mod` and `go.work` syntax,
//!   tolerant of half-typed text, every word with its chars.
//! - [`mod@project`]: a module, or a workspace of them, as a
//!   `weep_cargo::build::Project`: its main packages run as Fleet's `go`
//!   rows, its requirements, tools, replacements, exclusions and
//!   retractions, and the `go` commands it starts on a click.
//! - [`help`] (with [`registry`] and [`installed`]): help in `go.mod` behind
//!   `weep_crates::Helper`: the module proxy's versions, retractions and
//!   deprecations while `weep.go.registryLookups` is on, the module cache
//!   and `go.sum` always.
//!
//! [`build_tool`] is how the app finds it by the name the language table
//! gives (`gomod`), beside `weep_cargo::build_tool`.

pub mod help;
pub mod installed;
pub mod modfile;
pub mod project;
pub mod registry;

pub use help::GoHelp;

use std::borrow::Cow;
use std::sync::{Arc, LazyLock};
use weep_cargo::{BuildTool, Loader};

/// Go's modules as a build tool of the common tool: no machine-read
/// messages, but the `go` command's text lines ([`TEXT_LINES`]); coverage
/// through `go test -coverprofile` (rung 3's
/// `weep_run::testing::go::cover`); no places in `go.mod`'s text.
pub const GOMOD: BuildTool = BuildTool {
    id: Cow::Borrowed("gomod"),
    words: project::WORDS,
    loader: Loader::Native(project::load),
    with_messages: |_| None,
    coverage: Some(weep_run::testing::go::cover::COVERER),
    places: None,
    text_lines: Some(TEXT_LINES),
};

/// What the `go` command prints of a build's and `go vet`'s findings:
/// `./main.go:5:2: undefined: x`, relative to the folder it ran in, `go
/// vet`'s compile errors after `vet: ` (Go 1.26.10, checked), `vet.exe: `
/// on Windows (Go 1.26.1, checked: the tool's file name), with `\` in the
/// paths there (`lib\b.go:3:23:`, `..\lib\b.go`). Read from the steps
/// that build Go: `go build`, `go vet`, `go run`, `go test`, `go install`;
/// `go generate` leaves its generators' own output alone.
pub const TEXT_LINES: weep_cargo::build::TextLines = weep_cargo::build::TextLines {
    source: "go",
    prefixes: &["vet: ", "vet.exe: "],
    extensions: &["go"],
    reads: |program, args| {
        let name = program.rsplit(['/', '\\']).next().unwrap_or(program);
        let name = name.strip_suffix(".exe").unwrap_or(name);
        name == weep_run::go::PROGRAM
            && args
                .first()
                .is_some_and(|a| ["build", "vet", "run", "test", "install"].contains(&a.as_str()))
    },
};

/// The manifest help of the build tool with this name, of this crate's
/// (`gomod`, the name Go's row gives its build tool), beside
/// `weep_crates::help`, `weep_npm::manifest_help` and
/// `weep_pyproject::manifest_help`.
pub fn manifest_help(build_tool: &str) -> Option<Arc<weep_crates::Help>> {
    static HELPS: LazyLock<[Arc<weep_crates::Help>; 1]> = LazyLock::new(|| [Arc::new(help::HELP)]);
    HELPS.iter().find(|h| h.build_tool == build_tool).cloned()
}

/// The build tools this crate has.
pub fn build_tools() -> &'static [Arc<BuildTool>] {
    static TOOLS: LazyLock<[Arc<BuildTool>; 1]> = LazyLock::new(|| [Arc::new(GOMOD)]);
    &*TOOLS
}

/// The build tool with this name, of this crate's.
pub fn build_tool(id: &str) -> Option<Arc<BuildTool>> {
    build_tools().iter().find(|t| t.id == id).cloned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_tables_name_finds_the_build_tool() {
        let tool = build_tool("gomod").unwrap();
        assert_eq!(tool.words.name, "Go");
        assert!(tool.coverage.is_some() && tool.places.is_none());
        let lines = tool.text_lines.unwrap();
        let args = |words: &[&str]| words.iter().map(|w| w.to_string()).collect::<Vec<_>>();
        assert!((lines.reads)("/sdk/go/bin/go", &args(&["vet", "./..."])));
        assert!(!(lines.reads)("go", &args(&["generate", "./..."])));
        assert!(!(lines.reads)("gofmt", &args(&["build"])));
        let d = lines
            .read(
                "vet: ./m.go:2:14: declared and not used: x",
                std::path::Path::new("/w"),
            )
            .unwrap();
        assert_eq!(d.message, "declared and not used: x");
        assert!((tool.with_messages)(&["build".to_string()]).is_none());
        assert!(build_tool("npm").is_none());
        // Beside cargo's, not in its place.
        assert!(weep_cargo::build_tool("gomod").is_none());
    }

    /// The `go` command's lines on Windows (Go 1.26.1 windows/amd64, seen):
    /// `go vet` names a file with `\`, its compile errors after `vet.exe: `
    /// (`vet.exe: ..\lib\b.go:3:23: undefined: y`); a file with its drive
    /// (`.\main.go` and `C:\…` as the platform list has them): the drive's
    /// colon is no place's. The line, column and message are read the same
    /// on every system.
    #[test]
    fn windows_paths_are_read_with_their_drive_and_backslashes() {
        let lines = TEXT_LINES;
        let cwd = std::path::Path::new(r"C:\w\m");
        let d = lines
            .read(r"vet.exe: ..\lib\b.go:3:23: undefined: y", cwd)
            .unwrap();
        assert_eq!(d.message, "undefined: y");
        assert_eq!(
            d.spans[0].file_name,
            cwd.join(r"..\lib\b.go").display().to_string()
        );
        assert_eq!((d.spans[0].line_start, d.spans[0].column_start), (3, 23));
        let d = lines
            .read(
                r#"app\main.go:6:14: fmt.Printf format %d has arg "s" of wrong type string"#,
                cwd,
            )
            .unwrap();
        assert_eq!(
            d.spans[0].file_name,
            cwd.join(r"app\main.go").display().to_string()
        );
        let d = lines
            .read(
                r".\main.go:33:14: fmt.Sprintf format %d has arg s of wrong type string",
                cwd,
            )
            .unwrap();
        let span = &d.spans[0];
        assert_eq!((span.line_start, span.column_start), (33, 14));
        assert_eq!(
            d.message,
            "fmt.Sprintf format %d has arg s of wrong type string"
        );
        let d = lines
            .read(
                r"vet: C:\Users\u\AppData\Local\Temp\w\lib\b.go:3:17: undefined: y",
                cwd,
            )
            .unwrap();
        let span = &d.spans[0];
        assert_eq!((span.line_start, span.column_start), (3, 17));
        assert_eq!(d.message, "undefined: y");
        let d = lines
            .read("C:/w/m/c.go:2:1: missing return\r\n", cwd)
            .unwrap();
        assert_eq!(d.spans[0].line_start, 2);
        #[cfg(windows)]
        {
            let d = lines
                .read(r".\main.go:33:14: fmt.Sprintf format", cwd)
                .unwrap();
            assert_eq!(
                std::path::Path::new(&d.spans[0].file_name),
                cwd.join("main.go")
            );
            let d = lines
                .read(
                    r"vet: C:\Users\u\AppData\Local\Temp\w\lib\b.go:3:17: undefined: y",
                    cwd,
                )
                .unwrap();
            assert_eq!(
                d.spans[0].file_name,
                r"C:\Users\u\AppData\Local\Temp\w\lib\b.go"
            );
        }
    }

    #[test]
    fn the_tables_name_finds_the_help() {
        let help = manifest_help("gomod").unwrap();
        assert_eq!(help.lookups_key, "weep.go.registryLookups");
        assert_eq!((help.lock_file, help.cache), ("go.sum", "goproxy"));
        assert!(manifest_help("npm").is_none());
        // Beside cargo's, not in its place.
        assert!(weep_crates::help("gomod").is_none());
    }
}
