//! WEEP's own `weep.cmake` and `weep.ctest` rows (C and C++,
//! `docs/c-cpp.md`; the types and their fields are `weep_cmake::rows`'):
//! the command a row runs is the launcher, WEEP's own program called with
//! `--weep-cmake` (`weep_cmake::launcher`), which configures where the
//! build folder needs it, builds, and runs the target's executable or
//! CTest, so one command does what `cargo run` does; and the build a
//! debug session of a `weep.cmake` row starts with, which ends by naming
//! the executable in cargo's artifact message (`crate::cargo`'s `pick`
//! reads it).

use crate::cargo::{CargoTarget, DebugBuild, Selector};
use crate::config::{expand_variables, Command, RunConfig};
use crate::testing::cc::cover;
use serde_json::Value;
use std::path::Path;
use std::sync::{Arc, LazyLock};
use weep_cargo::BuildTool;
use weep_cmake::{rows, Action, Call};

pub use weep_cmake::rows::{is_row, CMAKE, CTEST};

/// A row's fields for `weep_cmake::rows::call`, Fleet's variables expanded
/// by `x`.
fn fields(config: &RunConfig, x: &dyn Fn(&str) -> String) -> rows::Fields {
    let text = |key: &str| {
        config
            .rest
            .get(key)
            .and_then(Value::as_str)
            .map(x)
            .filter(|v| !v.is_empty())
    };
    rows::Fields {
        action: text("action"),
        target: text("target"),
        file: text("file"),
        project: text("project"),
        preset: text("preset"),
        build_preset: text("buildPreset"),
        config: text("config"),
        args: config.args.iter().map(|a| x(a)).collect(),
    }
}

/// The launcher's program and arguments for a row of one of the two
/// types, with what the run tab shows for it.
pub fn row_command(
    config: &RunConfig,
    root: &Path,
    x: &dyn Fn(&str) -> String,
) -> Result<(String, Vec<String>, String), String> {
    let call = rows::call(&config.kind, &config.name, &fields(config, x), root)?;
    let program = weep_cmake::launcher::program().display().to_string();
    Ok((program, call.to_args(), call.display()))
}

/// The CMake build tool with its coverage ([`cover::COVERER`], which
/// resolves rows and so lives here): what the app finds by `name`.
pub fn build_tool(name: &str) -> Option<Arc<BuildTool>> {
    static TOOL: LazyLock<Arc<BuildTool>> = LazyLock::new(|| {
        Arc::new(BuildTool {
            coverage: Some(cover::COVERER),
            ..weep_cmake::CMAKE
        })
    });
    (name == TOOL.id).then(|| TOOL.clone())
}

/// `config` with its places absolute and Fleet's variables expanded, for a
/// reader that has the row and not the workspace at `root` (a coverage
/// run's, which starts in the project's folder). A row of another type
/// comes back as it is.
pub fn rooted(config: &RunConfig, root: &Path) -> RunConfig {
    let mut out = config.clone();
    if !is_row(&config.kind) {
        return out;
    }
    let absolute = |text: &str| {
        let text = expand_variables(text, root, None);
        root.join(text).display().to_string()
    };
    for key in ["project", "file"] {
        if let Some(Value::String(place)) = out.rest.get_mut(key) {
            if !place.is_empty() {
                *place = absolute(place);
            }
        }
    }
    for arg in &mut out.args {
        *arg = expand_variables(arg, root, None);
    }
    for value in out.environment.values_mut() {
        *value = expand_variables(value, root, None);
    }
    out.working_dir = Some(absolute(out.working_dir.as_deref().unwrap_or("")));
    out.environment_file = out.environment_file.as_deref().map(absolute);
    // The project the row leaves unsaid is the workspace's, or the file's.
    if out.kind == CTEST || out.rest.get("file").is_none() {
        let unsaid = out.rest.get("project").and_then(Value::as_str);
        if unsaid.is_none_or(str::is_empty) {
            out.rest
                .insert("project".into(), Value::String(root.display().to_string()));
        }
    } else if out.rest.get("project").is_none() {
        let file = out.rest.get("file").and_then(Value::as_str).map(Path::new);
        if let Some(top) = file.and_then(|f| weep_cmake::top_source(root, f)) {
            out.rest
                .insert("project".into(), Value::String(top.display().to_string()));
        }
    }
    out
}

/// The launcher's call a resolved command makes, if it is one.
pub fn call_of(command: &Command) -> Option<Call> {
    Call::parse(&command.args)
}

/// The build a debug session of a `weep.cmake` row starts with: the same
/// call asking for the executable instead of running it
/// ([`Action::Artifact`]), the row's arguments kept for the debuggee.
pub fn debug_build(command: &Command) -> Result<DebugBuild, String> {
    let mut call = call_of(command).ok_or("The row's command is not a CMake target's")?;
    match call.action {
        Action::Run => {}
        Action::Ctest => {
            return Err(
                "Debug a CTest test from the Tests tool, or its target as a weep.cmake row".into(),
            )
        }
        _ => return Err("Only a target that runs is debugged (\"action\": \"run\")".into()),
    }
    let program_args = std::mem::take(&mut call.args);
    call.action = Action::Artifact;
    let mut build = command.clone();
    build.args = call.to_args();
    build.display = call.display();
    Ok(DebugBuild {
        command: build,
        target: CargoTarget::Run,
        selector: Selector::default(),
        program_args,
        rust: false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cargo::{parse_message, pick, Message};

    fn row(value: Value) -> RunConfig {
        serde_json::from_value(value).unwrap()
    }

    #[test]
    fn a_rooted_row_resolves_the_same_from_anywhere() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        std::fs::create_dir_all(root.join("app/src")).unwrap();
        std::fs::write(root.join("app/CMakeLists.txt"), "project(x)\n").unwrap();
        std::fs::write(root.join("app/src/t.cpp"), "").unwrap();
        for value in [
            serde_json::json!({"type": "weep.cmake", "name": "t", "target": "t",
                "project": "app", "args": ["$PROJECT_DIR$/x"], "workingDir": "app"}),
            serde_json::json!({"type": "weep.cmake", "name": "t", "file": "app/src/t.cpp"}),
            serde_json::json!({"type": "weep.ctest", "name": "t", "project": "app"}),
        ] {
            let config = row(value);
            let there = config.command(root, None).unwrap();
            let elsewhere = rooted(&config, root)
                .command(&root.join("app"), None)
                .unwrap();
            assert_eq!(elsewhere.args, there.args);
            assert_eq!(elsewhere.cwd, there.cwd);
        }
        let other = row(serde_json::json!({"type": "command", "name": "c", "program": "x"}));
        assert_eq!(rooted(&other, root), other);
        assert!(build_tool("cmake").unwrap().coverage.is_some());
        assert!(build_tool("cargo").is_none());
    }

    #[test]
    fn a_row_runs_through_the_launcher() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        std::fs::write(root.join("CMakeLists.txt"), "project(x)\n").unwrap();
        let config = row(serde_json::json!({
            "type": "weep.cmake", "name": "hello", "target": "hello",
            "args": ["$PROJECT_DIR$/data.txt"], "workingDir": "sub"
        }));
        let command = config.command(root, None).unwrap();
        assert_eq!(Path::new(&command.program), weep_cmake::launcher::program());
        assert_eq!(command.cwd, root.join("sub"));
        let call = call_of(&command).unwrap();
        assert_eq!(call.action, Action::Run);
        assert_eq!(call.target.as_deref(), Some("hello"));
        assert_eq!(call.build, root.join("build"));
        // `$PROJECT_DIR$` is replaced in the text, the `/` after it kept.
        assert_eq!(call.args, [format!("{}/data.txt", root.display())]);
        assert!(
            command.display.starts_with("cmake --build"),
            "{}",
            command.display
        );

        // Its debug build asks for the executable; the debuggee keeps the
        // arguments, and the launcher's answer is picked as cargo's is.
        let build = debug_build(&command).unwrap();
        let again = call_of(&build.command).unwrap();
        assert_eq!(again.action, Action::Artifact);
        assert!(again.args.is_empty());
        assert_eq!(build.program_args, call.args);
        assert!(!build.rust);
        let exe = root.join("build").join("hello");
        let line = weep_cmake::launcher::artifact_message("hello", &exe, root);
        let Some(Message::Artifact(a)) = parse_message(&line) else {
            panic!("{line}")
        };
        let picked = pick(&[a], build.target, &build.selector).unwrap();
        assert_eq!(picked.executable, exe);

        // CTest's rows and a build are no debuggee.
        let ctest = row(serde_json::json!({"type": "weep.ctest", "name": "t"}));
        let command = ctest.command(root, None).unwrap();
        assert_eq!(call_of(&command).unwrap().action, Action::Ctest);
        assert!(debug_build(&command).is_err());
        let b = row(serde_json::json!({"type": "weep.cmake", "name": "b", "action": "build"}));
        assert!(debug_build(&b.command(root, None).unwrap()).is_err());
        // Without a CMakeLists.txt the row says what it needs.
        let other = tempfile::tempdir().unwrap();
        let e = config.command(other.path(), None).unwrap_err();
        assert!(e.contains("CMakeLists.txt"), "{e}");
    }
}
