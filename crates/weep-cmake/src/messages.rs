//! A CMake build's messages as the Problems tool takes a build's
//! (`weep_cargo::messages::Diagnostic`, cargo's shape, which the run tab
//! and the store already read): the compilers' lines as text, read in
//! the three forms the platforms' compilers print them, and CMake's own
//! errors and warnings.
//!
//! - GCC and Clang (and MinGW, and Clang on Windows):
//!   `path:line:col: error: message [-Wflag]`, also without the column,
//!   `fatal error:` and `warning:`; `note:` lines are left out (they
//!   belong to the line above, which already names the place).
//! - MSVC and clang-cl: `path(line): error C2065: message` and
//!   `path(line,col): warning C4101: ...`, with MSBuild's `[project]`
//!   at the end taken off.
//! - CMake: `CMake Error at CMakeLists.txt:7 (add_executable):` and its
//!   `CMake Warning` and `(dev)` kin, the message being the indented lines
//!   below it.
//!
//! A path not absolute is a compiler's in the build folder, or CMake's in
//! the source folder. Colours are taken off first. Who says it is the
//! code's first part ([`SOURCES`]): `compiler::-Wunused-variable`,
//! `compiler::C4101`, `cmake::`.

use std::path::{Path, PathBuf};
use weep_cargo::messages::{strip_ansi, Diagnostic, Level, Span};

/// The sources a code may start with (`<source>::<code>`), whose second
/// part is the code itself (empty: none): what the Problems tool names
/// as who reports the problem.
pub const SOURCES: [&str; 2] = ["compiler", "cmake"];

/// Reads a build's lines one at a time.
#[derive(Debug)]
pub struct Reader {
    source: PathBuf,
    build: PathBuf,
    /// CMake's message whose indented lines are still coming.
    pending: Option<(Diagnostic, Vec<String>)>,
}

impl Reader {
    pub fn new(source: &Path, build: &Path) -> Reader {
        Reader {
            source: source.to_path_buf(),
            build: build.to_path_buf(),
            pending: None,
        }
    }

    /// The diagnostics a line ends or makes (CMake's are said once their
    /// message has been read).
    pub fn feed(&mut self, line: &str) -> Vec<Diagnostic> {
        let line = strip_ansi(line);
        let line = line.trim_end_matches(['\r', '\n']);
        let mut out = Vec::new();
        if let Some((_, lines)) = &mut self.pending {
            // Its message is indented, blank lines within it.
            if line.starts_with(' ') || line.is_empty() {
                if !line.trim().is_empty() {
                    lines.push(line.trim().to_string());
                }
                return out;
            }
            out.extend(self.take_pending());
        }
        if let Some((d, ())) = self.cmake(line) {
            self.pending = Some((d, Vec::new()));
        } else if let Some(d) = gcc_line(line, &self.build).or_else(|| msvc_line(line, &self.build))
        {
            out.push(d);
        }
        out
    }

    /// The input ended.
    pub fn finish(&mut self) -> Vec<Diagnostic> {
        self.take_pending().into_iter().collect()
    }

    fn take_pending(&mut self) -> Option<Diagnostic> {
        let (mut d, lines) = self.pending.take()?;
        if !lines.is_empty() {
            d.message = lines.join(" ");
        }
        Some(d)
    }

    fn cmake(&self, line: &str) -> Option<(Diagnostic, ())> {
        let rest = line.strip_prefix("CMake ")?;
        let (kind, rest) = rest.split_once(" at ")?;
        let level = match kind {
            "Error" => Level::Error,
            "Warning" | "Warning (dev)" | "Deprecation Warning" => Level::Warning,
            _ => return None,
        };
        // `CMakeLists.txt:7 (add_executable):`, `cmake/x.cmake:3:`
        let rest = rest.trim_end().strip_suffix(':')?;
        let place = rest.split(" (").next()?;
        let (file, line_no) = place.rsplit_once(':')?;
        let line_no: usize = line_no.parse().ok()?;
        let command = rest
            .split_once(" (")
            .map(|(_, c)| c.trim_end_matches(')').to_string());
        let message = match &command {
            Some(c) => format!("CMake {} in {c}", kind.to_lowercase()),
            None => format!("CMake {}", kind.to_lowercase()),
        };
        let path = against(&self.source, file);
        Some((
            diagnostic(level, message, "cmake", "", &path, line_no, 1),
            (),
        ))
    }
}

fn against(base: &Path, file: &str) -> PathBuf {
    let p = Path::new(file);
    if p.is_absolute() || is_windows_absolute(file) {
        p.to_path_buf()
    } else {
        base.join(p)
    }
}

/// `C:\x` or `C:/x`, also where the platform is not Windows (a log read
/// elsewhere).
fn is_windows_absolute(file: &str) -> bool {
    let b = file.as_bytes();
    b.len() > 2 && b[0].is_ascii_alphabetic() && b[1] == b':' && (b[2] == b'\\' || b[2] == b'/')
}

fn diagnostic(
    level: Level,
    message: String,
    source: &str,
    code: &str,
    path: &Path,
    line: usize,
    column: usize,
) -> Diagnostic {
    Diagnostic {
        message,
        code: Some(format!("{source}::{code}")),
        level,
        spans: vec![Span {
            file_name: path.display().to_string(),
            byte_start: 0,
            byte_end: 0,
            line_start: line,
            line_end: line,
            column_start: column.max(1),
            column_end: column.max(1) + 1,
            is_primary: true,
            text: Vec::new(),
            label: None,
            suggested_replacement: None,
            suggestion_applicability: None,
            expansion: None,
        }],
        children: Vec::new(),
        rendered: None,
    }
}

fn level_of(word: &str) -> Option<Level> {
    match word {
        "error" | "fatal error" => Some(Level::Error),
        "warning" => Some(Level::Warning),
        _ => None,
    }
}

/// `path:line[:col]: (error|warning|fatal error): message [-Wflag]`.
pub fn gcc_line(line: &str, build: &Path) -> Option<Diagnostic> {
    // The path may hold a drive's colon; the place is the first `:<digits>`
    // after it that a `: <level>:` follows.
    let skip = if is_windows_absolute(line) { 2 } else { 0 };
    let mut search = skip;
    while let Some(at) = line[search..].find(':').map(|i| i + search) {
        search = at + 1;
        let file = &line[..at];
        if file.is_empty() {
            continue;
        }
        let rest = &line[at + 1..];
        let digits: usize = rest.chars().take_while(char::is_ascii_digit).count();
        if digits == 0 {
            continue;
        }
        let line_no: usize = rest[..digits].parse().ok()?;
        let mut rest = &rest[digits..];
        let mut column = 1;
        if let Some(r) = rest.strip_prefix(':') {
            let d = r.chars().take_while(char::is_ascii_digit).count();
            if d > 0 {
                column = r[..d].parse().unwrap_or(1);
                rest = &r[d..];
            }
        }
        let rest = rest.strip_prefix(": ")?;
        let (word, message) = rest.split_once(": ")?;
        let level = level_of(word)?;
        let (message, flag) = split_flag(message);
        let path = against(build, file);
        return Some(diagnostic(
            level, message, "compiler", &flag, &path, line_no, column,
        ));
    }
    None
}

/// A message's trailing `[-Wflag]` (or `[-Werror,-Wflag]`) apart.
fn split_flag(message: &str) -> (String, String) {
    let trimmed = message.trim_end();
    if let Some(open) = trimmed.rfind(" [") {
        let inside = &trimmed[open + 2..];
        if let Some(flag) = inside.strip_suffix(']') {
            if flag.starts_with("-W") || flag.starts_with("-f") {
                let flag = flag.rsplit(',').next().unwrap_or(flag);
                return (trimmed[..open].to_string(), flag.to_string());
            }
        }
    }
    (trimmed.to_string(), String::new())
}

/// `path(line[,col]): (error|warning|fatal error) CODE: message [project]`.
pub fn msvc_line(line: &str, build: &Path) -> Option<Diagnostic> {
    let line = line.trim_start();
    // MSBuild's `[C:\w\build\hello.vcxproj]` at the end.
    let line = match line.trim_end().strip_suffix(']') {
        Some(l)
            if l.contains(" [") && l.rsplit(" [").next().is_some_and(|p| p.ends_with("proj")) =>
        {
            l.rsplit_once(" [").map(|(l, _)| l).unwrap_or(l)
        }
        _ => line,
    };
    let close = line.find("): ")?;
    let open = line[..close].rfind('(')?;
    let file = &line[..open];
    if file.is_empty() {
        return None;
    }
    let place = &line[open + 1..close];
    let mut numbers = place.split(',').map(|n| n.trim().parse::<usize>());
    let line_no = numbers.next()?.ok()?;
    let column = match numbers.next() {
        Some(c) => c.ok()?,
        None => 1,
    };
    let rest = &line[close + 3..];
    let (head, message) = rest.split_once(": ")?;
    let (word, code) = match head.rsplit_once(' ') {
        Some((w, c)) if c.chars().next().is_some_and(|c| c.is_ascii_uppercase()) => (w, c),
        _ => (head, ""),
    };
    let level = level_of(word)?;
    let path = against(build, file);
    Some(diagnostic(
        level,
        message.trim().to_string(),
        "compiler",
        code,
        &path,
        line_no,
        column,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A relative name against a folder, joined as the platform joins it
    /// (`/w\CMakeLists.txt` on Windows).
    fn joined(folder: &str, name: &str) -> String {
        Path::new(folder).join(name).display().to_string()
    }

    fn read(lines: &[&str]) -> Vec<(String, usize, usize, Level, String, Option<String>)> {
        let mut r = Reader::new(Path::new("/w"), Path::new("/w/build"));
        let mut out = Vec::new();
        for l in lines {
            out.extend(r.feed(l));
        }
        out.extend(r.finish());
        out.into_iter()
            .map(|d| {
                let s = d.primary_span().unwrap().clone();
                (
                    s.file_name,
                    s.line_start,
                    s.column_start,
                    d.level,
                    d.message,
                    d.code,
                )
            })
            .collect()
    }

    #[test]
    fn gcc_and_clang_lines() {
        let got = read(&[
            "[2/6] Building CXX object CMakeFiles/hello.dir/src/main.cpp.o",
            "/w/src/main.cpp: In function 'int main()':",
            "/w/src/main.cpp:3:18: warning: unused variable 'unused' [-Wunused-variable]",
            "    3 | int main(){ int unused; return 0; }",
            "/w/src/main.cpp:4:3: error: 'foo' was not declared in this scope",
            "/w/src/main.cpp:4:3: note: suggested alternative: 'for'",
            "In file included from /w/src/a.c:1:",
            "../src/b.h:2:10: fatal error: missing.h: No such file or directory",
            "\x1b[1m/w/src/c.c:7:1: \x1b[0;1;35mwarning: \x1b[0mno newline [-Werror,-Wnewline-eof]\x1b[0m",
            "/w/src/d.c:9: error: old style",
            "ninja: build stopped: subcommand failed.",
        ]);
        let w = Level::Warning;
        let e = Level::Error;
        assert_eq!(
            got,
            [
                (
                    "/w/src/main.cpp".into(),
                    3,
                    18,
                    w.clone(),
                    "unused variable 'unused'".into(),
                    Some("compiler::-Wunused-variable".into())
                ),
                (
                    "/w/src/main.cpp".into(),
                    4,
                    3,
                    e.clone(),
                    "'foo' was not declared in this scope".into(),
                    Some("compiler::".into())
                ),
                (
                    joined("/w/build", "../src/b.h"),
                    2,
                    10,
                    e.clone(),
                    "missing.h: No such file or directory".into(),
                    Some("compiler::".into())
                ),
                (
                    "/w/src/c.c".into(),
                    7,
                    1,
                    w,
                    "no newline".into(),
                    Some("compiler::-Wnewline-eof".into())
                ),
                (
                    "/w/src/d.c".into(),
                    9,
                    1,
                    e,
                    "old style".into(),
                    Some("compiler::".into())
                ),
            ]
        );
    }

    #[test]
    fn windows_paths_and_msvc_lines() {
        let got = read(&[
            r"C:\w\src\main.c:3:5: error: use of undeclared identifier 'x'",
            r"C:\w\src\main.cpp(3): error C2065: 'x': undeclared identifier",
            r"  C:\w\src\main.cpp(4,9): warning C4101: 'unused': unreferenced local variable [C:\w\build\hello.vcxproj]",
            r"main.cpp(5,1): fatal error C1004: unexpected end-of-file found",
            r"LINK : fatal error LNK1104: cannot open file 'x.lib'",
            r"C:\w\src\clang.cpp(6,2): error: expected ';' after expression",
        ]);
        let msgs: Vec<(String, usize, usize, String, Option<String>)> = got
            .into_iter()
            .map(|(f, l, c, _, m, code)| (f, l, c, m, code))
            .collect();
        assert_eq!(
            msgs,
            [
                (
                    r"C:\w\src\main.c".into(),
                    3,
                    5,
                    "use of undeclared identifier 'x'".into(),
                    Some("compiler::".into())
                ),
                (
                    r"C:\w\src\main.cpp".into(),
                    3,
                    1,
                    "'x': undeclared identifier".into(),
                    Some("compiler::C2065".into())
                ),
                (
                    r"C:\w\src\main.cpp".into(),
                    4,
                    9,
                    "'unused': unreferenced local variable".into(),
                    Some("compiler::C4101".into())
                ),
                (
                    Path::new("/w/build").join("main.cpp").display().to_string(),
                    5,
                    1,
                    "unexpected end-of-file found".into(),
                    Some("compiler::C1004".into())
                ),
                (
                    r"C:\w\src\clang.cpp".into(),
                    6,
                    2,
                    "expected ';' after expression".into(),
                    Some("compiler::".into())
                ),
            ]
        );
    }

    #[test]
    fn cmakes_own_errors_take_their_indented_message() {
        let got = read(&[
            "-- Configuring incomplete, errors occurred!",
            "CMake Error at CMakeLists.txt:7 (add_executable):",
            "  Cannot find source file:",
            "",
            "    src/gone.cpp",
            "",
            "",
            "CMake Warning (dev) at cmake/x.cmake:3:",
            "  Something odd.",
            "This warning is for project developers.",
            "CMake Error at /abs/CMakeLists.txt:2 (project):",
            "  No CMAKE_CXX_COMPILER could be found.",
        ]);
        assert_eq!(
            got,
            [
                (
                    joined("/w", "CMakeLists.txt"),
                    7,
                    1,
                    Level::Error,
                    "Cannot find source file: src/gone.cpp".into(),
                    Some("cmake::".into())
                ),
                (
                    joined("/w", "cmake/x.cmake"),
                    3,
                    1,
                    Level::Warning,
                    "Something odd.".into(),
                    Some("cmake::".into())
                ),
                (
                    "/abs/CMakeLists.txt".into(),
                    2,
                    1,
                    Level::Error,
                    "No CMAKE_CXX_COMPILER could be found.".into(),
                    Some("cmake::".into())
                ),
            ]
        );
    }

    /// The lines Windows 11's compilers printed for `return missing;` on
    /// line 2 (2026-12-22): MSVC through MSBuild (Visual Studio's
    /// generator) and through Ninja, and clang-cl through Ninja, with the
    /// lines around them.
    #[test]
    fn the_lines_msvc_and_clang_cl_printed_on_windows() {
        let got = read(&[
            "MSBuild version 17.14.60+43b635718 for .NET Framework",
            "  Building Custom Rule C:/w/CMakeLists.txt",
            "  bad.c",
            r"C:\w\bad.c(2,10): error C2065: 'missing': undeclared identifier [C:\w\build\bad.vcxproj]",
            r"C:\w\bad.c(2): error C2065: 'missing': undeclared identifier",
            "ninja: build stopped: subcommand failed.",
            r"C:\w\bad.c(2,10): error: use of undeclared identifier 'missing'",
            "1 error generated.",
        ]);
        let places: Vec<(String, usize, usize, Level, Option<String>)> = got
            .into_iter()
            .map(|(f, l, c, level, _, code)| (f, l, c, level, code))
            .collect();
        let at = |column, code: &str| {
            (
                r"C:\w\bad.c".to_string(),
                2,
                column,
                Level::Error,
                Some(code.to_string()),
            )
        };
        assert_eq!(
            places,
            [
                at(10, "compiler::C2065"),
                at(1, "compiler::C2065"),
                at(10, "compiler::")
            ]
        );
    }

    #[test]
    fn other_lines_are_no_problems() {
        for line in [
            "[1/2] Linking CXX executable hello",
            "-- Build files have been written to: /w/build",
            "main.cpp:(.text+0x5): undefined reference to `foo'",
            "/usr/bin/ld: main.o: in function `main':",
            "12:30:01: note: the time",
            "Hello from main: 3",
            "",
        ] {
            assert!(read(&[line]).is_empty(), "{line}");
        }
    }
}
