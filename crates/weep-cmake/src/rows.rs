//! WEEP's own `.fleet/run.json` types for CMake (Fleet has none;
//! `docs/weep-ids.md`), and the launcher's [`Call`] a row of them makes.
//!
//! `weep.cmake`, a CMake target:
//!
//! - `target`: the target; or `file`: a source file, the target being the
//!   executable that compiles it (known once the folder is configured);
//! - `action`: `run` (the default: build it, then run its executable),
//!   `build` (the target, or everything without one), `configure`;
//! - `project`: the top source folder (absolute, or against the
//!   workspace's root; by default the top folder above `file`, else the
//!   root); `preset`, `buildPreset`: CMake's presets; `config`: a
//!   multi-configuration generator's configuration (`Debug` by default);
//! - `args`: the program's arguments (Fleet's `command` rows' field), and
//!   Fleet's common `workingDir`, `environment`, `environmentFile`,
//!   `dependsOn`, `allowParallelRun`.
//!
//! `weep.ctest`, CTest in the project's build folder after a build of
//! everything: `project`, `preset`, `buildPreset`, `config`, and `args`,
//! CTest's own (`["-R", "^unit$"]`).

use crate::call::{Action, Call};
use crate::folder;
use std::path::{Path, PathBuf};

/// The two types.
pub const CMAKE: &str = "weep.cmake";
pub const CTEST: &str = "weep.ctest";

/// Whether a run.json `"type"` is one of them.
pub fn is_row(kind: &str) -> bool {
    kind == CMAKE || kind == CTEST
}

/// A regular expression CTest's `-R` matches `name` alone with.
pub fn exact(name: &str) -> String {
    let mut out = String::from("^");
    for c in name.chars() {
        if "\\^$.|?*+()[]{}".contains(c) {
            out.push('\\');
        }
        out.push(c);
    }
    out.push('$');
    out
}

/// A row's fields, as read from its JSON with Fleet's variables expanded.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Fields {
    pub action: Option<String>,
    pub target: Option<String>,
    pub file: Option<String>,
    pub project: Option<String>,
    pub preset: Option<String>,
    pub build_preset: Option<String>,
    pub config: Option<String>,
    pub args: Vec<String>,
}

fn against(root: &Path, path: &str) -> PathBuf {
    let p = Path::new(path);
    if p.is_absolute() {
        p.to_path_buf()
    } else {
        root.join(p)
    }
}

/// The launcher's call for a row of type `kind` named `name` in the
/// workspace at `root`. Reads files (the presets, the folders) to decide
/// the build folder; starts nothing.
pub fn call(kind: &str, name: &str, fields: &Fields, root: &Path) -> Result<Call, String> {
    let file = fields
        .file
        .as_deref()
        .filter(|f| !f.is_empty())
        .map(|f| against(root, f));
    let source = match fields.project.as_deref().filter(|p| !p.is_empty()) {
        Some(p) => against(root, p),
        None => file
            .as_deref()
            .and_then(|f| folder::top_source(root, f))
            .unwrap_or_else(|| root.to_path_buf()),
    };
    if !source.join(folder::MANIFEST).is_file() {
        return Err(format!(
            "'{name}' needs a CMake project: {} has no {}",
            source.display(),
            folder::MANIFEST
        ));
    }
    let presets = crate::presets::Presets::read(&source)?;
    // A build preset names its configure preset.
    let preset = fields.preset.clone().or_else(|| {
        fields
            .build_preset
            .as_deref()
            .and_then(|b| presets.configure_of_build(b))
    });
    let dir = folder::decide(&source, &presets, preset.as_deref());
    let action = match kind {
        CTEST => Action::Ctest,
        CMAKE => match fields.action.as_deref().unwrap_or("run") {
            "run" => Action::Run,
            "build" => Action::Build,
            "configure" => Action::Configure,
            other => {
                return Err(format!(
                    "'{name}': no action '{other}' (run, build or configure)"
                ))
            }
        },
        other => return Err(format!("'{other}' is not a CMake row")),
    };
    if action == Action::Run && fields.target.is_none() && file.is_none() {
        return Err(format!(
            "'{name}' names no target to run (\"target\" or \"file\")"
        ));
    }
    let mut call = Call::new(action, source, dir.path.clone());
    call.preset = dir.preset().map(str::to_string);
    call.build_preset = fields.build_preset.clone();
    call.config = fields.config.clone();
    call.target = fields.target.clone().filter(|t| !t.is_empty());
    call.file = if call.target.is_none() { file } else { None };
    call.args = fields.args.clone();
    Ok(call)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_is_matched_alone() {
        assert_eq!(exact("unit"), "^unit$");
        assert_eq!(exact("a.b (x)+"), r"^a\.b \(x\)\+$");
    }

    #[test]
    fn a_row_becomes_the_launchers_call() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        std::fs::create_dir_all(root.join("app/src")).unwrap();
        std::fs::write(root.join("app/CMakeLists.txt"), "").unwrap();
        std::fs::write(root.join("app/src/main.cpp"), "").unwrap();
        let fields = Fields {
            file: Some("app/src/main.cpp".into()),
            args: vec!["1".into()],
            ..Fields::default()
        };
        let c = call(CMAKE, "main", &fields, root).unwrap();
        assert_eq!(c.action, Action::Run);
        assert_eq!(c.source, root.join("app"));
        assert_eq!(c.build, root.join("app/build"));
        assert_eq!(c.file, Some(root.join("app/src/main.cpp")));
        assert_eq!(
            (c.target.as_deref(), c.args.as_slice()),
            (None, &["1".to_string()][..])
        );
        // A target and a project; a configure.
        let fields = Fields {
            target: Some("hello".into()),
            project: Some(root.join("app").display().to_string()),
            action: Some("configure".into()),
            ..Fields::default()
        };
        let c = call(CMAKE, "c", &fields, root).unwrap();
        assert_eq!(
            (c.action, c.target.as_deref()),
            (Action::Configure, Some("hello"))
        );
        // CTest's.
        let c = call(
            CTEST,
            "t",
            &Fields {
                project: Some("app".into()),
                ..Fields::default()
            },
            root,
        )
        .unwrap();
        assert_eq!(c.action, Action::Ctest);
        // What cannot run says why.
        let e = call(CMAKE, "x", &Fields::default(), root).unwrap_err();
        assert!(e.contains("has no CMakeLists.txt"), "{e}");
        let e = call(
            CMAKE,
            "x",
            &Fields {
                project: Some("app".into()),
                ..Fields::default()
            },
            root,
        )
        .unwrap_err();
        assert!(e.contains("names no target"), "{e}");
        let bad = Fields {
            project: Some("app".into()),
            action: Some("fly".into()),
            ..Fields::default()
        };
        assert!(call(CMAKE, "x", &bad, root)
            .unwrap_err()
            .contains("no action 'fly'"));
        // A build preset's configure preset decides the folder.
        std::fs::write(
            root.join("app/CMakePresets.json"),
            r#"{"version": 3, "configurePresets": [{"name": "a", "binaryDir": "out/a"},
               {"name": "b", "binaryDir": "out/b"}],
               "buildPresets": [{"name": "b-all", "configurePreset": "b"}]}"#,
        )
        .unwrap();
        let fields = Fields {
            project: Some("app".into()),
            build_preset: Some("b-all".into()),
            action: Some("build".into()),
            ..Fields::default()
        };
        let c = call(CMAKE, "b", &fields, root).unwrap();
        assert_eq!(c.build, root.join("app/out/b"));
        assert_eq!(
            (c.preset.as_deref(), c.build_preset.as_deref()),
            (Some("b"), Some("b-all"))
        );
    }
}
