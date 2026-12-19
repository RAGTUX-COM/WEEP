//! Shell profiles: Fleet's `terminal.profiles` rows and the shells a machine
//! offers without any.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// One row of `terminal.profiles`, as Fleet's `Profile` class stores it:
/// a name for the chooser, the program and its arguments.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Profile {
    pub name: String,
    pub program: String,
    #[serde(default)]
    pub args: Vec<String>,
}

impl Profile {
    pub fn new(name: impl Into<String>, program: impl Into<String>, args: Vec<String>) -> Profile {
        Profile {
            name: name.into(),
            program: program.into(),
            args,
        }
    }

    /// The rows of the setting's value (an array of `{name, program, args}`
    /// objects); rows that do not parse are skipped, a missing value is none.
    pub fn from_setting(value: Option<&serde_json::Value>) -> Vec<Profile> {
        match value {
            Some(serde_json::Value::Array(rows)) => rows
                .iter()
                .filter_map(|row| serde_json::from_value::<Profile>(row.clone()).ok())
                .filter(|p| !p.program.is_empty())
                .map(|mut p| {
                    if p.name.is_empty() {
                        p.name = program_name(&p.program);
                    }
                    p
                })
                .collect(),
            _ => Vec::new(),
        }
    }

    /// The shells on this machine, named as Fleet names its built-in
    /// profiles (`pwsh`, `powershell`, `cmd` on Windows; `$SHELL` first,
    /// then `bash`, `zsh`, `fish` and `sh` elsewhere).
    pub fn discover() -> Vec<Profile> {
        let path: Vec<PathBuf> = std::env::var_os("PATH")
            .map(|p| std::env::split_paths(&p).collect())
            .unwrap_or_default();
        let shell = std::env::var("SHELL").ok();
        Self::discover_in(&path, shell.as_deref(), cfg!(windows))
    }

    /// [`discover`](Self::discover) against a given `PATH` and `$SHELL`.
    pub fn discover_in(path: &[PathBuf], shell: Option<&str>, windows: bool) -> Vec<Profile> {
        let mut found: Vec<Profile> = Vec::new();
        let mut add = |name: &str, program: String| {
            if !found.iter().any(|p| p.name == name) {
                found.push(Profile::new(name, program, Vec::new()));
            }
        };
        if windows {
            for name in ["pwsh", "powershell", "cmd"] {
                if let Some(p) = find_program(name, path, true) {
                    add(name, p.display().to_string());
                }
            }
        } else {
            if let Some(shell) = shell.filter(|s| !s.is_empty()) {
                add(&program_name(shell), shell.to_string());
            }
            for name in ["bash", "zsh", "fish", "sh"] {
                if let Some(p) = find_program(name, path, false) {
                    add(name, p.display().to_string());
                }
            }
        }
        found
    }

    /// The profile `terminal.profile.default` names, else the first one.
    /// Fleet's `system` is the system's shell (`$SHELL`'s profile), unless a
    /// profile has that name.
    pub fn default_of<'a>(name: Option<&str>, profiles: &'a [Profile]) -> Option<&'a Profile> {
        let shell = std::env::var("SHELL").ok();
        Self::default_in(name, profiles, shell.as_deref().filter(|_| !cfg!(windows)))
    }

    /// [`default_of`](Self::default_of) with the system's shell given
    /// (`$SHELL`; none on Windows, where `system` is the first shell found).
    pub fn default_in<'a>(
        name: Option<&str>,
        profiles: &'a [Profile],
        shell: Option<&str>,
    ) -> Option<&'a Profile> {
        let named = |n: &str| profiles.iter().find(|p| p.name.eq_ignore_ascii_case(n));
        let system = || {
            let shell = shell.filter(|s| !s.is_empty())?;
            profiles
                .iter()
                .find(|p| p.program == shell)
                .or_else(|| named(&program_name(shell)))
        };
        name.filter(|n| !n.is_empty())
            .and_then(|n| {
                named(n).or_else(|| n.eq_ignore_ascii_case(SYSTEM).then(system).flatten())
            })
            .or_else(|| profiles.first())
    }
}

/// Fleet's `terminal.profile.default` for the system's shell (its default on
/// Linux and macOS).
pub const SYSTEM: &str = "system";

/// `PATH` with `dir` in front: `current` (the app's `PATH`) after it, without
/// a second `dir`. None when either cannot be written as text.
pub fn path_with(dir: &Path, current: Option<&std::ffi::OsStr>) -> Option<String> {
    let mut dirs = vec![dir.to_path_buf()];
    if let Some(current) = current {
        dirs.extend(std::env::split_paths(current).filter(|d| d != dir));
    }
    std::env::join_paths(dirs).ok()?.into_string().ok()
}

/// `pwsh` for `C:\Program Files\PowerShell\7\pwsh.exe`, `zsh` for `/bin/zsh`.
pub fn program_name(program: &str) -> String {
    let name = program
        .rsplit(['/', '\\'])
        .next()
        .filter(|n| !n.is_empty())
        .unwrap_or(program)
        .to_string();
    match name
        .strip_suffix(".exe")
        .or_else(|| name.strip_suffix(".EXE"))
    {
        Some(stem) => stem.to_string(),
        None => name,
    }
}

/// The first `name` (plus `.exe` on Windows) on `path`.
pub fn find_program(name: &str, path: &[PathBuf], windows: bool) -> Option<PathBuf> {
    let candidates: Vec<String> = if windows {
        vec![format!("{name}.exe"), name.to_string()]
    } else {
        vec![name.to_string()]
    };
    path.iter()
        .flat_map(|dir| candidates.iter().map(move |c| dir.join(c)))
        .find(|p: &PathBuf| Path::is_file(p))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_fleet_rows() {
        let value = serde_json::json!([
            {"name": "zsh", "program": "/bin/zsh", "args": ["-l"]},
            {"name": "", "program": "/usr/bin/fish"},
            {"program": ""},
            "not a row"
        ]);
        let profiles = Profile::from_setting(Some(&value));
        assert_eq!(
            profiles,
            vec![
                Profile::new("zsh", "/bin/zsh", vec!["-l".into()]),
                Profile::new("fish", "/usr/bin/fish", vec![]),
            ]
        );
        assert!(Profile::from_setting(None).is_empty());
    }

    #[test]
    fn names_programs() {
        assert_eq!(
            program_name(r"C:\Program Files\PowerShell\7\pwsh.exe"),
            "pwsh"
        );
        assert_eq!(program_name("/bin/zsh"), "zsh");
        assert_eq!(program_name("bash"), "bash");
    }

    #[test]
    fn picks_the_default_by_name() {
        let all = vec![
            Profile::new("pwsh", "pwsh.exe", vec![]),
            Profile::new("cmd", "cmd.exe", vec![]),
        ];
        assert_eq!(Profile::default_of(Some("CMD"), &all).unwrap().name, "cmd");
        assert_eq!(
            Profile::default_of(Some("fish"), &all).unwrap().name,
            "pwsh"
        );
        assert_eq!(Profile::default_of(None, &all).unwrap().name, "pwsh");
        assert!(Profile::default_of(None, &[]).is_none());
    }

    #[test]
    fn system_is_the_systems_shell() {
        let all = vec![
            Profile::new("bash", "/usr/bin/bash", vec![]),
            Profile::new("zsh", "/usr/bin/zsh", vec![]),
        ];
        let pick = |name, shell| Profile::default_in(Some(name), &all, shell).unwrap();
        assert_eq!(pick("system", Some("/usr/bin/zsh")).name, "zsh");
        assert_eq!(pick("System", Some("/bin/zsh")).name, "zsh");
        // No `$SHELL`, or one not among the profiles: the first.
        assert_eq!(pick("system", None).name, "bash");
        assert_eq!(pick("system", Some("/bin/fish")).name, "bash");
        // A profile named "system" is that profile.
        let named = vec![
            Profile::new("bash", "/usr/bin/bash", vec![]),
            Profile::new("system", "/bin/sh", vec![]),
        ];
        assert_eq!(
            Profile::default_in(Some("system"), &named, Some("/usr/bin/bash"))
                .unwrap()
                .program,
            "/bin/sh"
        );
    }

    #[test]
    fn puts_a_folder_first_on_the_path() {
        let dir = Path::new("/w/node_modules/.bin");
        let current = std::env::join_paths(["/usr/bin", "/w/node_modules/.bin", "/bin"]).unwrap();
        let expected = std::env::join_paths(["/w/node_modules/.bin", "/usr/bin", "/bin"]).unwrap();
        assert_eq!(path_with(dir, Some(&current)).as_deref(), expected.to_str());
        assert_eq!(
            path_with(dir, None).as_deref(),
            Some("/w/node_modules/.bin")
        );
    }

    #[test]
    fn discovers_shells_on_a_path() {
        let dir = tempfile::tempdir().unwrap();
        for name in ["bash", "zsh.exe", "pwsh.exe"] {
            std::fs::write(dir.path().join(name), "").unwrap();
        }
        let path = vec![dir.path().to_path_buf()];
        let unix = Profile::discover_in(&path, Some("/usr/bin/fish"), false);
        assert_eq!(
            unix.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(),
            vec!["fish", "bash"]
        );
        let windows = Profile::discover_in(&path, None, true);
        assert_eq!(
            windows.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(),
            vec!["pwsh"]
        );
    }
}
