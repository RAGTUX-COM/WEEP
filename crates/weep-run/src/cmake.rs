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
use crate::config::{Command, RunConfig};
use serde_json::Value;
use std::path::Path;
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
