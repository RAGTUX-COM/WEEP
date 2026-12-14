//! What a `CMakeLists.txt`'s own text starts (`weep_cargo::build::Places`,
//! the gutter's run icons in a manifest): an `add_executable` line runs
//! (and debugs) its target, an `add_test` line runs its test through
//! CTest. Read from the text as the editor has it, saved or not; nothing
//! else is read and nothing starts.
//!
//! The text is read by a small reader of CMake's command syntax
//! ([`commands`]): command names, quoted, bracket and unquoted arguments,
//! line and bracket comments.

use crate::rows;
use serde_json::json;
use std::ops::Range;
use std::path::Path;
use weep_cargo::build::{Launch, Place};

/// One argument of a command.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Arg {
    /// Its text, a quoted one's without its quotes.
    pub text: String,
    /// Its chars in the text (with the quotes).
    pub range: Range<usize>,
}

/// One command invocation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Command {
    pub name: String,
    /// The chars of its name.
    pub name_range: Range<usize>,
    pub args: Vec<Arg>,
}

/// The commands of a CMake text, in order.
pub fn commands(text: &str) -> Vec<Command> {
    let chars: Vec<char> = text.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c == '#' {
            i = skip_comment(&chars, i);
            continue;
        }
        if c.is_ascii_alphabetic() || c == '_' {
            let start = i;
            while i < chars.len() && (chars[i].is_ascii_alphanumeric() || chars[i] == '_') {
                i += 1;
            }
            let name: String = chars[start..i].iter().collect();
            let mut j = i;
            while j < chars.len() && (chars[j] == ' ' || chars[j] == '\t') {
                j += 1;
            }
            if j < chars.len() && chars[j] == '(' {
                let (args, end) = arguments(&chars, j + 1);
                out.push(Command {
                    name,
                    name_range: start..i,
                    args,
                });
                i = end;
            }
            continue;
        }
        if c == '"' {
            i = quoted(&chars, i).1;
            continue;
        }
        i += 1;
    }
    out
}

/// The end of a comment at `at` (`#...` to the line's end, or `#[[...]]`).
fn skip_comment(chars: &[char], at: usize) -> usize {
    if let Some(end) = bracket(chars, at + 1) {
        return end.1;
    }
    let mut i = at;
    while i < chars.len() && chars[i] != '\n' {
        i += 1;
    }
    i
}

/// A bracket argument at `at` (`[[...]]`, `[=[...]=]`): its text and the
/// char after it.
fn bracket(chars: &[char], at: usize) -> Option<(String, usize)> {
    if chars.get(at) != Some(&'[') {
        return None;
    }
    let mut i = at + 1;
    let mut level = 0;
    while chars.get(i) == Some(&'=') {
        level += 1;
        i += 1;
    }
    if chars.get(i) != Some(&'[') {
        return None;
    }
    let start = i + 1;
    let close: Vec<char> = std::iter::once(']')
        .chain(std::iter::repeat_n('=', level))
        .chain(std::iter::once(']'))
        .collect();
    let mut j = start;
    while j + close.len() <= chars.len() {
        if chars[j..j + close.len()] == close[..] {
            return Some((chars[start..j].iter().collect(), j + close.len()));
        }
        j += 1;
    }
    Some((chars[start..].iter().collect(), chars.len()))
}

/// A quoted argument at `at`: its text and the char after it.
fn quoted(chars: &[char], at: usize) -> (String, usize) {
    let mut i = at + 1;
    let mut text = String::new();
    while i < chars.len() {
        match chars[i] {
            '\\' if i + 1 < chars.len() => {
                text.push(chars[i + 1]);
                i += 2;
            }
            '"' => return (text, i + 1),
            c => {
                text.push(c);
                i += 1;
            }
        }
    }
    (text, i)
}

/// The arguments from `at` (after the `(`) to the matching `)`, and the
/// char after it.
fn arguments(chars: &[char], at: usize) -> (Vec<Arg>, usize) {
    let mut args = Vec::new();
    let mut depth = 0;
    let mut i = at;
    while i < chars.len() {
        let c = chars[i];
        match c {
            '#' => i = skip_comment(chars, i),
            '"' => {
                let (text, end) = quoted(chars, i);
                args.push(Arg {
                    text,
                    range: i..end,
                });
                i = end;
            }
            '[' if bracket(chars, i).is_some() => {
                let (text, end) = bracket(chars, i).unwrap_or_default();
                args.push(Arg {
                    text,
                    range: i..end,
                });
                i = end;
            }
            '(' => {
                depth += 1;
                i += 1;
            }
            ')' if depth == 0 => return (args, i + 1),
            ')' => {
                depth -= 1;
                i += 1;
            }
            c if c.is_whitespace() => i += 1,
            _ => {
                let start = i;
                while i < chars.len() {
                    let d = chars[i];
                    if d.is_whitespace() || d == '(' || d == ')' || d == '#' || d == '"' {
                        break;
                    }
                    i += 1;
                }
                args.push(Arg {
                    text: chars[start..i].iter().collect(),
                    range: start..i,
                });
            }
        }
    }
    (args, i)
}

/// A name a run can be given: no variable in it.
fn plain(name: &str) -> bool {
    !name.is_empty() && !name.contains("${") && !name.contains("$<")
}

/// The places of a `CMakeLists.txt` at `manifest` in the workspace at
/// `root`, from `text`.
pub fn places(manifest: &Path, root: &Path, text: &str) -> Vec<Place> {
    let dir = manifest.parent().unwrap_or(root);
    let project = crate::folder::top_source(root, manifest).unwrap_or_else(|| dir.to_path_buf());
    let project = project.display().to_string();
    let mut out = Vec::new();
    for c in commands(text) {
        match c.name.to_ascii_lowercase().as_str() {
            "add_executable" => {
                let Some(name) = c.args.first() else { continue };
                let imported = c
                    .args
                    .iter()
                    .skip(1)
                    .any(|a| a.text == "IMPORTED" || a.text == "ALIAS");
                if imported || !plain(&name.text) {
                    continue;
                }
                out.push(Place {
                    name: name.range.clone(),
                    launch: Launch {
                        row: json!({
                            "type": rows::CMAKE,
                            "name": name.text,
                            "target": name.text,
                            "project": project,
                        }),
                        debug: true,
                    },
                });
            }
            "add_test" => {
                // `add_test(NAME x COMMAND ...)`, or the old `add_test(x cmd)`.
                let name = match c.args.first() {
                    Some(a) if a.text == "NAME" => c.args.get(1),
                    other => other,
                };
                let Some(name) = name.filter(|n| plain(&n.text)) else {
                    continue;
                };
                out.push(Place {
                    name: name.range.clone(),
                    launch: Launch {
                        row: json!({
                            "type": rows::CTEST,
                            "name": format!("CTest {}", name.text),
                            "project": project,
                            "args": ["-R", rows::exact(&name.text)],
                        }),
                        debug: false,
                    },
                });
            }
            _ => {}
        }
    }
    out
}

/// What a run icon on a source file's `main` starts: the executable target
/// that compiles `file` in its top project, read from the build folder's
/// reply; before the folder is configured, the target that compiles the
/// file, found once the launcher has configured it. `None` where no
/// `CMakeLists.txt` is above the file, or the reply says no executable
/// compiles it. Reads files; starts nothing.
pub fn program(file: &Path, root: &Path) -> Option<Launch> {
    let project = crate::folder::top_source(root, file)?;
    let build = crate::folder::decide_at(&project, None);
    let stem = file
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let row = match crate::api::Reply::read(&build.path) {
        Ok(reply) => {
            let target = reply.config(None)?.executable_of(file)?;
            json!({
                "type": rows::CMAKE,
                "name": target.name,
                "target": target.name,
                "project": project.display().to_string(),
            })
        }
        Err(_) => json!({
            "type": rows::CMAKE,
            "name": stem,
            "file": file.display().to_string(),
            "project": project.display().to_string(),
        }),
    };
    Some(Launch { row, debug: true })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn commands_and_their_arguments_are_read() {
        let text = "# add_executable(no x.c)\nproject(\"dé mo\" CXX) #[[\nadd_test(gone)\n]]\nadd_executable( hello\n  src/main.cpp # a note\n  $<$<CONFIG:Debug>:dbg.c>)\nset(X [==[a ) b]==])\nif(X)\nendif()";
        let found = commands(text);
        let names: Vec<&str> = found.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(names, ["project", "add_executable", "set", "if", "endif"]);
        assert_eq!(found[0].args[0].text, "dé mo");
        let exe = &found[1];
        let args: Vec<&str> = exe.args.iter().map(|a| a.text.as_str()).collect();
        assert_eq!(args, ["hello", "src/main.cpp", "$<$<CONFIG:Debug>:dbg.c>"]);
        let chars: Vec<char> = text.chars().collect();
        let at = |r: &Range<usize>| chars[r.clone()].iter().collect::<String>();
        assert_eq!(at(&exe.name_range), "add_executable");
        assert_eq!(at(&exe.args[0].range), "hello");
        assert_eq!(found[2].args[1].text, "a ) b");
    }

    #[test]
    fn executables_and_tests_get_their_run_icons() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        std::fs::create_dir(root.join("tools")).unwrap();
        std::fs::write(root.join("CMakeLists.txt"), "").unwrap();
        let text = "add_executable(hello main.cpp)\nadd_executable(Other::tool IMPORTED)\nadd_executable(alias ALIAS hello)\nadd_executable(${NAME} x.c)\nadd_test(NAME unit COMMAND unit)\nADD_TEST(old_style hello 1)\nadd_test(NAME ${T} COMMAND x)\nadd_library(lib a.c)\n";
        let manifest = root.join("tools/CMakeLists.txt");
        let found = places(&manifest, root, text);
        let chars: Vec<char> = text.chars().collect();
        let rows: Vec<(String, String, bool)> = found
            .iter()
            .map(|p| {
                (
                    chars[p.name.clone()].iter().collect(),
                    p.launch.row["type"].as_str().unwrap().to_string(),
                    p.launch.debug,
                )
            })
            .collect();
        assert_eq!(
            rows,
            [
                ("hello".to_string(), "weep.cmake".to_string(), true),
                ("unit".to_string(), "weep.ctest".to_string(), false),
                ("old_style".to_string(), "weep.ctest".to_string(), false),
            ]
        );
        // The top project's folder, not the subfolder's.
        assert_eq!(found[0].launch.row["project"], root.display().to_string());
        assert_eq!(found[0].launch.row["target"], "hello");
        assert_eq!(found[1].launch.row["args"], json!(["-R", "^unit$"]));
        assert!(places(&manifest, root, "project(x)").is_empty());
    }

    #[test]
    fn a_sources_main_runs_the_target_that_compiles_it() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        std::fs::create_dir_all(root.join("app/src")).unwrap();
        let file = root.join("app/src/main.c");
        std::fs::write(&file, "int main(void) { return 0; }\n").unwrap();
        // No CMake project above it: nothing.
        assert!(program(&file, root).is_none());
        std::fs::write(
            root.join("app/CMakeLists.txt"),
            "add_executable(app src/main.c)\n",
        )
        .unwrap();
        // Not configured: the file names its target at the run.
        let launch = program(&file, root).unwrap();
        assert_eq!(launch.row["file"], file.display().to_string());
        assert_eq!(
            launch.row["project"],
            root.join("app").display().to_string()
        );
        assert_eq!(launch.row["name"], "main");
        assert!(launch.debug);
    }
}
