//! IL and decompiled C# of a project's built assembly through ILSpy's
//! `ilspycmd` (MIT; the C# and F# pack's rung 6, `docs/csharp.md`, "Rung
//! 6: IL, traces, JSON, the test jump"; `weep/dotnet/show-il-code` and
//! `weep/dotnet/show-decompiled-code`):
//!
//! - **The assembly**: the project of the file (rung 2's rule,
//!   [`super::project_of`]) built as a debug session builds it (rung 4's
//!   line, [`build_line`]: `dotnet build <project> --no-restore -t:Build
//!   -getProperty:TargetPath -getResultOutputFile:<file>`, the first of
//!   several target frameworks), so the view is of the text on disk; the
//!   assembly is the path the build names ([`super::debug::built_assembly`]).
//!   Rung 5's build tool should hand this its own build at the join.
//! - **The view**: `ilspycmd --disable-updatecheck [-il] [-t <type>] -r
//!   <the assembly's folder> <assembly>` ([`args`]): `--disable-updatecheck`
//!   always, as without it ilspycmd asks nuget.org for a newer version of
//!   itself (its help: "the automatic update check"); the type the one
//!   under the caret by its metadata name (`weep_syntax::dotnettypes`),
//!   else the whole assembly. ilspycmd 9.1 prints the whole assembly's IL
//!   whatever `-t` says (seen); 11.3 the type's alone (seen): either way
//!   the document opens at the type's `.class` line ([`il_type_line`]),
//!   and decompiled C# at its declaration ([`cs_type_line`]).
//! - **Found**: in WEEP's own folder (`tools/ilspycmd`, where the click
//!   installs it), else on `PATH`. Missing, it is said with
//!   [`INSTALL_LINE`] and an install into WEEP's folder on the user's click
//!   through `dotnet tool install --tool-path` (decision 9's manager),
//!   never unasked (rule 4). Run under WEEP's .NET environment with
//!   `DOTNET_ROLL_FORWARD=Major`, so a tool built for an older runtime
//!   runs on a machine that has only a newer one ([`environment`]).

use std::path::{Path, PathBuf};

/// The program's name, and the .NET tool's package id.
pub const PROGRAM: &str = "ilspycmd";

/// What a user types to install it (WEEP's click installs into its own
/// folder instead).
pub const INSTALL_LINE: &str = "dotnet tool install --global ilspycmd";

/// Which view of the assembly.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum View {
    /// Its IL.
    Il,
    /// Decompiled C#.
    CSharp,
}

impl View {
    /// The document's extension: `.il` (no row: plain text), `.cs` (C#'s
    /// colours).
    pub fn extension(self) -> &'static str {
        match self {
            View::Il => "il",
            View::CSharp => "cs",
        }
    }
}

/// `ilspycmd` in WEEP's own folder (`own`: `<config>/tools/ilspycmd`,
/// [`super::tool_folder`]),
/// else on `path` (the `PATH` value).
pub fn find(own: Option<&Path>, path: Option<&std::ffi::OsStr>) -> Option<PathBuf> {
    if let Some(found) = own.and_then(|own| weep_toolchain::find_on(PROGRAM, Some(own.as_os_str())))
    {
        return Some(found);
    }
    weep_toolchain::find_on(PROGRAM, path)
}

/// The build that names the project's assembly: rung 4's debug build
/// (`dotnet build <project> --no-restore -t:Build -getProperty:TargetPath
/// -getResultOutputFile:<result>`), with `framework` where the project
/// has several (`dotnet build` builds them all, and asked for one
/// property answers with none).
pub fn build_line(project: &Path, framework: Option<&str>, result: &Path) -> Vec<String> {
    let mut args = vec![
        "build".to_string(),
        project.display().to_string(),
        "--no-restore".to_string(),
        "-t:Build".to_string(),
        "-getProperty:TargetPath".to_string(),
        format!("-getResultOutputFile:{}", result.display()),
    ];
    if let Some(tfm) = framework {
        args.extend(["--framework".to_string(), tfm.to_string()]);
    }
    args
}

/// The framework to build: the first of a project's `TargetFrameworks`,
/// even where it names one (read as text, as rung 2's offered rows read
/// it): a project of `TargetFrameworks` builds each framework apart, and
/// its outer build answers no `TargetPath` (checked against SDK 10.0.404).
pub fn framework_of(project_text: &str) -> Option<String> {
    let list = super::element(project_text, "TargetFrameworks")?;
    list.split(';')
        .map(str::trim)
        .find(|f| !f.is_empty())
        .map(str::to_string)
}

/// `ilspycmd`'s arguments for `view` of `assembly`, of the type
/// `type_name` (its metadata name) or the whole assembly. Its references
/// are looked for beside it (`-r`: a project's other projects and
/// packages are copied into its output folder).
pub fn args(view: View, assembly: &Path, type_name: Option<&str>) -> Vec<String> {
    let mut args = vec!["--disable-updatecheck".to_string()];
    if view == View::Il {
        args.push("-il".to_string());
    }
    if let Some(name) = type_name {
        args.extend(["-t".to_string(), name.to_string()]);
    }
    if let Some(dir) = assembly.parent().filter(|d| !d.as_os_str().is_empty()) {
        args.extend(["-r".to_string(), dir.display().to_string()]);
    }
    args.push(assembly.display().to_string());
    args
}

/// The variables `ilspycmd` runs with, over WEEP's .NET environment for
/// the workspace at `dir`: a tool built for an older runtime rolls forward
/// to the newest installed (nixpkgs' 9.1 wraps its own runtime; the .NET
/// tool 11.3 runs on .NET 10, both seen).
pub fn environment(dir: &Path) -> Vec<(String, Option<String>)> {
    let mut env = weep_toolchain::environment_of_at("dotnet", dir);
    env.push(("DOTNET_ROLL_FORWARD".to_string(), Some("Major".to_string())));
    env
}

/// What a failed run says: the first line of its error that is not a
/// stack frame (ilspycmd prints an exception's message and its stack, or
/// a sentence and "Specify --help ..."), else its exit.
pub fn failure_words(code: Option<i32>, stderr: &str, stdout: &str) -> String {
    let said = stderr
        .lines()
        .chain(stdout.lines())
        .map(str::trim)
        .find(|l| !l.is_empty() && !l.starts_with("at ") && !l.starts_with("Specify --help"));
    let said = said.map(|l| {
        // An exception's type before its message.
        match l.split_once(": ") {
            Some((ty, message)) if ty.ends_with("Exception") && !ty.contains(' ') => message,
            _ => l,
        }
    });
    match (said, code) {
        (Some(line), _) => format!("ilspycmd: {line}"),
        (None, Some(code)) => format!("ilspycmd exited with code {code}"),
        (None, None) => "ilspycmd did not finish".to_string(),
    }
}

/// A type's last part as IL and C# print it: no generic count, no
/// namespace (`Demo.Box`1` as `Box`).
fn plain(name: &str) -> &str {
    let last = name.rsplit(['.', '+']).next().unwrap_or(name);
    last.split('`').next().unwrap_or(last)
}

/// The name at the end of an IL `.class` header line: its last word
/// without a generic's parameters or quotes.
fn il_header_name(line: &str) -> Option<&str> {
    let line = line.trim();
    if !line.starts_with(".class") {
        return None;
    }
    let last = line.split_whitespace().last()?;
    let last = last.split('<').next().unwrap_or(last);
    Some(last.trim_matches('\''))
}

/// The 0-based line of the `.class` header of the type `full_name` (a
/// metadata name, `Ns.Outer+Inner`) in `il`: its outer types found first,
/// a nested one among the `nested` headers after them; else the first
/// header of its own name, as ilspycmd 11.3 prints a nested type alone.
pub fn il_type_line(il: &str, full_name: &str) -> Option<usize> {
    let parts: Vec<&str> = full_name.split('+').collect();
    let lines: Vec<&str> = il.lines().collect();
    let mut at = 0;
    let mut found = None;
    for (i, line) in lines.iter().enumerate() {
        let Some(name) = il_header_name(line) else {
            continue;
        };
        let nested = line.contains(" nested ");
        let wanted = parts[at];
        let matches = if at == 0 {
            !nested && name == wanted
        } else {
            nested && name == wanted
        };
        if matches {
            if at + 1 == parts.len() {
                found = Some(i);
                break;
            }
            at += 1;
        }
    }
    found.or_else(|| {
        let own = parts.last()?;
        lines.iter().position(|l| {
            il_header_name(l).is_some_and(|n| n == *own || n.ends_with(&format!(".{own}")))
        })
    })
}

/// The 0-based line where decompiled C# declares the type `full_name`:
/// the first line declaring a type of its plain name (`class Circle`,
/// `public static class Main`, `record Box<T>`).
pub fn cs_type_line(cs: &str, full_name: &str) -> Option<usize> {
    let own = plain(full_name);
    let keywords = ["class", "struct", "interface", "enum", "record", "delegate"];
    cs.lines().position(|line| {
        let words: Vec<&str> = line
            .split(|c: char| !(c.is_alphanumeric() || c == '_' || c == '@'))
            .filter(|w| !w.is_empty())
            .collect();
        let code = line.trim_start();
        if code.starts_with("//") || code.starts_with('[') {
            return false;
        }
        words.iter().enumerate().any(|(i, w)| {
            keywords.contains(w)
                && words[i + 1..]
                    .iter()
                    .any(|n| n.trim_start_matches('@') == own)
        })
    })
}

/// The document's name in WEEP's cache for `view` of `type_name` (else the
/// assembly's whole): `<type>.il`, `<type>.cs`, `<assembly>.il`; `+` and
/// a backtick kept out of file names.
pub fn document_name(view: View, assembly: &Path, type_name: Option<&str>) -> String {
    let stem = match type_name {
        Some(name) => name.replace(['+', '`', '/', '\\', ':'], "_"),
        None => assembly
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("assembly")
            .to_string(),
    };
    format!("{stem}.{}", view.extension())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_command_lines() {
        let assembly = Path::new("/w/App/bin/Debug/net10.0/App.dll");
        assert_eq!(
            args(View::Il, assembly, None),
            [
                "--disable-updatecheck",
                "-il",
                "-r",
                "/w/App/bin/Debug/net10.0",
                "/w/App/bin/Debug/net10.0/App.dll"
            ]
        );
        assert_eq!(
            args(View::CSharp, assembly, Some("Demo.Circle+Inner")),
            [
                "--disable-updatecheck",
                "-t",
                "Demo.Circle+Inner",
                "-r",
                "/w/App/bin/Debug/net10.0",
                "/w/App/bin/Debug/net10.0/App.dll"
            ]
        );
        assert_eq!(
            build_line(
                Path::new("/w/App/App.csproj"),
                Some("net8.0"),
                Path::new("/c/r.json")
            ),
            [
                "build",
                "/w/App/App.csproj",
                "--no-restore",
                "-t:Build",
                "-getProperty:TargetPath",
                "-getResultOutputFile:/c/r.json",
                "--framework",
                "net8.0"
            ]
        );
        let several = "<Project><PropertyGroup><TargetFrameworks> net8.0;net10.0</TargetFrameworks></PropertyGroup></Project>";
        assert_eq!(framework_of(several).as_deref(), Some("net8.0"));
        let one = "<Project><PropertyGroup><TargetFrameworks>net10.0</TargetFrameworks></PropertyGroup></Project>";
        assert_eq!(framework_of(one).as_deref(), Some("net10.0"));
        let single = "<Project><PropertyGroup><TargetFramework>net10.0</TargetFramework></PropertyGroup></Project>";
        assert_eq!(framework_of(single), None);
        assert!(environment(Path::new("/w"))
            .contains(&("DOTNET_ROLL_FORWARD".to_string(), Some("Major".to_string()))));
    }

    #[test]
    fn found_in_weeps_folder_before_path() {
        let dir = tempfile::tempdir().unwrap();
        let own = dir.path().join("own");
        let on_path = dir.path().join("bin");
        for d in [&own, &on_path] {
            std::fs::create_dir_all(d).unwrap();
            let exe = d.join(if cfg!(windows) {
                "ilspycmd.exe"
            } else {
                "ilspycmd"
            });
            std::fs::write(&exe, "").unwrap();
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(&exe, std::fs::Permissions::from_mode(0o755)).unwrap();
            }
        }
        let path = on_path.as_os_str();
        assert!(find(Some(&own), Some(path)).unwrap().starts_with(&own));
        assert!(find(Some(&dir.path().join("none")), Some(path))
            .unwrap()
            .starts_with(&on_path));
        assert_eq!(find(None, None), None);
    }

    /// Windows: ilspycmd 11.3 is published per runtime, and `dotnet tool
    /// install --tool-path` leaves `ilspycmd.cmd` (no `.exe`) in the
    /// folder (SDK 11.0.101, seen); it is found there.
    #[cfg(windows)]
    #[test]
    fn a_cmd_shim_in_weeps_folder_is_found() {
        let dir = tempfile::tempdir().unwrap();
        let shim = dir.path().join("ilspycmd.cmd");
        std::fs::write(&shim, "@echo off\r\n").unwrap();
        assert_eq!(find(Some(dir.path()), None), Some(shim));
    }

    /// ilspycmd 9.1's IL of the whole assembly, as printed (shortened).
    const IL: &str = "// IL code: App\n.class private auto ansi '<Module>'\n{\n} // end of class <Module>\n\n\
        .class public auto ansi beforefieldinit Demo.Shapes.Circle\n\textends [System.Runtime]System.Object\n{\n\
        \t// Nested Types\n\t.class nested public auto ansi beforefieldinit Inner\n\t\textends [System.Runtime]System.Object\n\
        \t{\n\t} // end of class Inner\n\n} // end of class Demo.Shapes.Circle\n\n\
        .class public auto ansi beforefieldinit Demo.Shapes.Box`1<T>\n\textends [System.Runtime]System.Object\n{\n}\n\
        .class public auto ansi abstract sealed beforefieldinit Demo.Shapes.Program\n";

    #[test]
    fn the_types_line_in_il() {
        assert_eq!(il_type_line(IL, "Demo.Shapes.Circle"), Some(5));
        assert_eq!(il_type_line(IL, "Demo.Shapes.Circle+Inner"), Some(9));
        assert_eq!(il_type_line(IL, "Demo.Shapes.Box`1"), Some(16));
        assert_eq!(il_type_line(IL, "Demo.Shapes.Program"), Some(20));
        assert_eq!(il_type_line(IL, "Demo.Shapes.Gone"), None);
        // 11.3's IL of a nested type alone: its own header.
        let alone = "// IL code: App\n.class nested public auto ansi beforefieldinit Inner\n";
        assert_eq!(il_type_line(alone, "Demo.Shapes.Circle+Inner"), Some(1));
    }

    #[test]
    fn the_types_line_in_csharp() {
        let cs = "using System;\n\nnamespace Demo.Shapes;\n\n// class Circle in a comment\n\
                  [Serializable]\npublic class Circle\n{\n\tpublic class Inner\n\t{\n\t}\n}\n\
                  public record Box<T>(T Item);\n";
        assert_eq!(cs_type_line(cs, "Demo.Shapes.Circle"), Some(6));
        assert_eq!(cs_type_line(cs, "Demo.Shapes.Circle+Inner"), Some(8));
        assert_eq!(cs_type_line(cs, "Demo.Shapes.Box`1"), Some(12));
        assert_eq!(cs_type_line(cs, "Nope"), None);
    }

    #[test]
    fn what_a_failure_says() {
        let stderr = "System.InvalidOperationException: Could not find type definition Demo.Nope in type system.\n   at ICSharpCode.Decompiler.CSharp.CSharpDecompiler.DecompileType(FullTypeName fullTypeName)\n";
        assert_eq!(
            failure_words(Some(70), stderr, ""),
            "ilspycmd: Could not find type definition Demo.Nope in type system."
        );
        let out = "File '/w/x.dll' does not exist!\nSpecify --help for a list of available options and commands.\n";
        assert_eq!(
            failure_words(Some(1), "", out),
            "ilspycmd: File '/w/x.dll' does not exist!"
        );
        assert_eq!(
            failure_words(Some(3), "", ""),
            "ilspycmd exited with code 3"
        );
        assert_eq!(failure_words(None, "", ""), "ilspycmd did not finish");
    }

    #[test]
    fn the_documents_names() {
        let a = Path::new("/w/bin/App.dll");
        assert_eq!(document_name(View::Il, a, None), "App.il");
        assert_eq!(
            document_name(View::CSharp, a, Some("Demo.Box`1+Item")),
            "Demo.Box_1_Item.cs"
        );
    }
}
