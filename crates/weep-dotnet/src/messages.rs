//! MSBuild's lines as the Problems tool takes a build's
//! (`weep_cargo::messages::Diagnostic`): the canonical error format every
//! .NET compiler and MSBuild itself print in (SDK 10.0.404, seen):
//!
//! ```text
//! /w/src/Lib/Class1.cs(25,31): error CS0029: Cannot implicitly convert type 'string' to 'int' [/w/src/Lib/Lib.csproj]
//! /w/src/FLib/Library.fs(4,13): warning FS0025: Incomplete pattern matches [/w/src/FLib/FLib.fsproj]
//! /w/src/App/App.csproj : error NU1101: Unable to find package X [/w/Demo.sln]
//! /w/a/a.csproj : error MSB4236: The SDK 'X/1.0.0' specified could not be found.
//! ```
//!
//! A line with a place is a finding there; one that names a file alone
//! (a project's, NuGet's and the SDK's errors) is a finding on that file's
//! first line. The code says who reports it first (`dotnet::CS0029`,
//! [`SOURCE`]), as a CMake build's do. Lines without a code (MSBuild's
//! probing messages under an error) and those that name no file
//! (`MSBUILD : error MSB1009`) are left to the run tab.

use std::path::{Path, PathBuf};
use weep_cargo::messages::{strip_ansi, Diagnostic, Level, Span};

/// Who the Problems tool says reported a .NET build's finding: the first
/// part of its code.
pub const SOURCE: &str = "dotnet";

/// Whether a step's program and arguments are a `dotnet` line that
/// builds: its lines are read.
pub fn reads(program: &str, args: &[String]) -> bool {
    let name = program.rsplit(['/', '\\']).next().unwrap_or(program);
    let name = name.strip_suffix(".exe").unwrap_or(name);
    name == weep_run::dotnet::PROGRAM
        && args.first().is_some_and(|a| {
            [
                "build", "run", "test", "watch", "pack", "publish", "clean", "restore", "msbuild",
            ]
            .contains(&a.as_str())
        })
}

/// Reads a step's lines: each finding once, though MSBuild says it where
/// it happens and again in the build's summary.
#[derive(Debug)]
pub struct Reader {
    cwd: PathBuf,
    seen: std::collections::HashSet<(String, usize, usize, Option<String>, String)>,
}

impl Reader {
    /// A reader of a step run in `cwd`.
    pub fn new(cwd: &Path) -> Reader {
        Reader {
            cwd: cwd.to_path_buf(),
            seen: Default::default(),
        }
    }

    /// The finding a line says, where it was not said before.
    pub fn feed(&mut self, line: &str) -> Option<Diagnostic> {
        let d = read(line, &self.cwd)?;
        let span = d.spans.first()?;
        let key = (
            span.file_name.clone(),
            span.line_start,
            span.column_start,
            d.code.clone(),
            d.message.clone(),
        );
        self.seen.insert(key).then_some(d)
    }
}

/// The finding a line says, a relative file against `cwd`; `None` for any
/// other line.
pub fn read(line: &str, cwd: &Path) -> Option<Diagnostic> {
    let line = strip_ansi(line);
    let line = line.trim();
    // MSBuild's `[<project>]` at the end.
    let line = match line.strip_suffix(']').and_then(|l| l.rsplit_once(" [")) {
        Some((before, project)) if project.contains("proj") || project.contains(".sln") => before,
        _ => line,
    };
    // `<origin>: <category> <code>: <message>`, the category after the
    // first `: ` that one of the two words follows.
    let (at, level) = [(": error ", Level::Error), (": warning ", Level::Warning)]
        .into_iter()
        .filter_map(|(mark, level)| Some((line.find(mark)?, mark.len(), level)))
        .min_by_key(|(at, ..)| *at)
        .map(|(at, len, level)| ((at, len), level))?;
    let origin = line[..at.0].trim();
    let rest = &line[at.0 + at.1..];
    let (code, message) = rest.split_once(':')?;
    let code = code.trim();
    let message = message.trim();
    if code.is_empty()
        || !code.chars().all(|c| c.is_ascii_alphanumeric())
        || !code.starts_with(|c: char| c.is_ascii_uppercase())
        || message.is_empty()
    {
        return None;
    }
    // `file(line,col)` or `file(line,col,endline,endcol)`, else the file.
    let (file, place) = match origin.strip_suffix(')').and_then(|o| o.rsplit_once('(')) {
        Some((file, numbers)) => {
            let numbers: Vec<usize> = numbers
                .split(',')
                .map(|n| n.trim().parse())
                .collect::<Result<_, _>>()
                .ok()?;
            match numbers.as_slice() {
                [l] => (file, (*l, 1, *l, 2)),
                [l, c] => (file, (*l, *c, *l, c + 1)),
                [l, c, el, ec] => (file, (*l, *c, *el, *ec)),
                _ => return None,
            }
        }
        None => (origin, (1, 1, 1, 2)),
    };
    // No file: MSBuild's own word (`MSBUILD`, `CSC`).
    if file.is_empty() || !file.contains(['.', '/', '\\']) || place.0 == 0 {
        return None;
    }
    let path = if Path::new(file).is_absolute() {
        PathBuf::from(file)
    } else {
        cwd.join(file)
    };
    Some(Diagnostic {
        message: message.to_string(),
        code: Some(format!("{SOURCE}::{code}")),
        level,
        spans: vec![Span {
            file_name: path.display().to_string(),
            byte_start: 0,
            byte_end: 0,
            line_start: place.0,
            line_end: place.2.max(place.0),
            column_start: place.1.max(1),
            column_end: place.3.max(place.1 + 1),
            is_primary: true,
            text: Vec::new(),
            label: None,
            suggested_replacement: None,
            suggestion_applicability: None,
            expansion: None,
        }],
        children: Vec::new(),
        rendered: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(d: &Diagnostic) -> (String, usize, usize, &str, &str, bool) {
        let s = &d.spans[0];
        (
            s.file_name.clone(),
            s.line_start,
            s.column_start,
            d.code.as_deref().unwrap(),
            d.message.as_str(),
            d.level == Level::Error,
        )
    }

    #[test]
    fn msbuilds_lines_are_findings() {
        let cwd = Path::new("/w");
        let d = read(
            "/w/src/Lib/Class1.cs(25,31): error CS0029: Cannot implicitly convert type 'string' to 'int' [/w/src/Lib/Lib.csproj]",
            cwd,
        )
        .unwrap();
        assert_eq!(
            row(&d),
            (
                "/w/src/Lib/Class1.cs".into(),
                25,
                31,
                "dotnet::CS0029",
                "Cannot implicitly convert type 'string' to 'int'",
                true
            )
        );
        let d = read(
            "    src/FLib/Library.fs(4,13,4,20): warning FS0025: Incomplete pattern matches on this expression. [/w/src/FLib/FLib.fsproj]\r\n",
            cwd,
        )
        .unwrap();
        assert_eq!(
            row(&d),
            (
                cwd.join("src/FLib/Library.fs").display().to_string(),
                4,
                13,
                "dotnet::FS0025",
                "Incomplete pattern matches on this expression.",
                false
            )
        );
        assert_eq!(d.spans[0].column_end, 20);
        // A project's own error: its first line.
        let d = read(
            "/w/a/a.csproj : error MSB4236: The SDK 'Example.Sdk/1.0.0' specified could not be found.",
            cwd,
        )
        .unwrap();
        assert_eq!(
            (row(&d).0.as_str(), row(&d).1, row(&d).3),
            ("/w/a/a.csproj", 1, "dotnet::MSB4236")
        );
        let d = read(
            "/w/src/App/App.csproj : error NU1101: Unable to find package X. No packages exist with this id in source(s): nuget.org [/w/Demo.sln]",
            cwd,
        )
        .unwrap();
        assert_eq!(row(&d).3, "dotnet::NU1101");
        assert!(row(&d).4.ends_with("nuget.org"));
        // A message with ": error " in it is read at its first.
        let d = read(
            "/w/a.cs(1,1): warning CS1030: #warning: error ahead: no [/w/a.csproj]",
            cwd,
        )
        .unwrap();
        assert_eq!((row(&d).3, row(&d).5), ("dotnet::CS1030", false));
    }

    /// Windows' lines (SDK 11.0.101 on Windows 11, seen): the drive's
    /// colon is no category's, the place is the file's with its
    /// backslashes, and the summary's repeat counts once.
    #[cfg(windows)]
    #[test]
    fn windows_lines_keep_their_drive_and_count_once() {
        let cwd = Path::new(r"C:\w");
        let line = r"C:\w\src\Lib\Class1.cs(25,31): error CS0029: Cannot implicitly convert type 'string' to 'int' [C:\w\src\Lib\Lib.csproj]";
        let d = read(line, cwd).unwrap();
        assert_eq!(
            row(&d),
            (
                r"C:\w\src\Lib\Class1.cs".into(),
                25,
                31,
                "dotnet::CS0029",
                "Cannot implicitly convert type 'string' to 'int'",
                true
            )
        );
        let d = read(
            r"C:\My Projects\a\a.csproj : error MSB4236: The SDK 'Example.Sdk/1.0.0' specified could not be found. [C:\My Projects\Demo.sln]",
            cwd,
        )
        .unwrap();
        assert_eq!(
            (row(&d).0.as_str(), row(&d).1, row(&d).3),
            (r"C:\My Projects\a\a.csproj", 1, "dotnet::MSB4236")
        );
        let d = read(
            r"src\B.cs(2,3): warning CS0168: unused [C:\w\B.csproj]",
            cwd,
        )
        .unwrap();
        assert_eq!(row(&d).0, r"C:\w\src\B.cs");
        let mut reader = Reader::new(cwd);
        assert!(reader.feed(line).is_some());
        assert!(reader.feed("Build FAILED.").is_none());
        assert!(reader.feed(&format!("{line}\r")).is_none());
    }

    #[test]
    fn a_finding_said_again_in_the_summary_counts_once() {
        let mut reader = Reader::new(Path::new("/w"));
        let line = "/w/a.cs(2,3): error CS0029: no [/w/a.csproj]";
        assert!(reader.feed(line).is_some());
        assert!(reader.feed("Build FAILED.").is_none());
        assert!(reader.feed(line).is_none());
        assert!(reader
            .feed("/w/a.cs(2,9): error CS0029: no [/w/a.csproj]")
            .is_some());
    }

    #[test]
    fn other_lines_are_left_alone() {
        let cwd = Path::new("/w");
        for line in [
            "",
            "Build FAILED.",
            "    2 Error(s)",
            "  Lib -> /w/src/Lib/bin/Debug/net10.0/Lib.dll",
            "MSBUILD : error MSB1009: Project file does not exist.",
            "/w/a/a.csproj : error : Could not resolve SDK \"Example.Sdk\".",
            "/w/a/a.csproj : error :   SDK resolver \"X\" returned null.",
            "Unhandled exception: error in program: it failed",
            "/w/a.cs(0,0): error CS0001: zero is no line",
            "x.cs(a,b): error CS0001: no numbers",
        ] {
            assert!(read(line, cwd).is_none(), "{line}");
        }
    }

    #[test]
    fn the_steps_that_are_read() {
        let args = |words: &[&str]| words.iter().map(|w| w.to_string()).collect::<Vec<_>>();
        assert!(reads("dotnet", &args(&["build", "X.sln"])));
        assert!(reads("/usr/share/dotnet/dotnet", &args(&["test"])));
        assert!(reads(
            "C:\\dotnet\\dotnet.exe",
            &args(&["run", "--project", "a"])
        ));
        assert!(!reads("dotnet", &args(&["fsi", "s.fsx"])));
        assert!(!reads("dotnet", &[]));
        assert!(!reads("msbuild", &args(&["build"])));
    }
}
