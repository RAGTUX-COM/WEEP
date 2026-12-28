//! The launcher: WEEP's own program called with [`FLAG`] first
//! ([`main`]), the one process a `weep.cmake` or `weep.ctest` row starts
//! (`crate::call`). It does what `cargo run` does for cargo:
//!
//! 1. writes WEEP's file API query into the build folder;
//! 2. configures when the folder has no reply yet (or when asked to):
//!    with the configure preset where one is named, else `cmake -S -B`
//!    with `CMAKE_EXPORT_COMPILE_COMMANDS` on (for clangd), and in WEEP's
//!    own new folder also Ninja where it is on `PATH` and the `Debug`
//!    build type for a single-configuration generator;
//! 3. builds the target (`cmake --build`), or everything;
//! 4. runs the target's executable with the arguments (or `ctest`), or
//!    prints the executable for the debugger.
//!
//! Every command is printed before it runs, as cargo prints its steps,
//! so a run tab shows what happened. The decisions are plain functions,
//! tested on every platform; the process itself is tested against the
//! real CMake (`tests/real.rs`).

use crate::api::{self, Reply};
use crate::call::{Action, Call, BUILT, FLAG};
use crate::cover;
use std::ffi::OsString;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;

/// The configuration a multi-configuration generator builds when the row
/// names none, and the build type WEEP's own folder is configured with:
/// what a debugger needs.
pub const DEFAULT_CONFIG: &str = "Debug";

/// The program a row's command starts: `WEEP_CMAKE_LAUNCHER` where set (the
/// tests' and probes' way to point at a launcher of their own), else WEEP
/// itself.
pub fn program() -> PathBuf {
    std::env::var_os("WEEP_CMAKE_LAUNCHER")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::current_exe().ok())
        .unwrap_or_else(|| PathBuf::from("weep"))
}

/// Whether a generator builds several configurations in one folder.
pub fn is_multi_config(generator: &str) -> bool {
    generator.starts_with("Visual Studio")
        || generator == "Xcode"
        || generator.contains("Multi-Config")
}

/// CMake's default generator when none is given: Visual Studio's on
/// Windows (several configurations), Unix Makefiles elsewhere (one).
pub fn default_is_multi_config(windows: bool) -> bool {
    windows
}

/// Whether WEEP's own new folder is configured for Ninja: where it is on
/// `PATH`; on Windows only inside a developer prompt (`VCINSTALLDIR` or
/// `VSINSTALLDIR` set) or with the compilers named (`CC`, `CXX`), since
/// Ninja finds MSVC only there and CMake's own Visual Studio generator
/// finds it anywhere.
pub fn use_ninja(on_path: bool, windows: bool, compilers_named: bool) -> bool {
    on_path && (!windows || compilers_named)
}

/// What configures the folder: the arguments after `cmake`. `fresh`: the
/// folder has no cache yet (WEEP's own new folder, or a preset's), so the
/// generator and build type are WEEP's to pick; `ninja`: Ninja is on
/// `PATH`; `windows`: the platform's default generator is Visual
/// Studio's.
pub fn configure_args(call: &Call, fresh: bool, ninja: bool, windows: bool) -> Vec<String> {
    let mut args: Vec<String> = Vec::new();
    match &call.preset {
        Some(preset) => {
            args.extend(["--preset".into(), preset.clone()]);
            // The preset's own folder, unless the call names another.
            args.extend(["-S".into(), call.source.display().to_string()]);
        }
        None => {
            args.extend([
                "-S".into(),
                call.source.display().to_string(),
                "-B".into(),
                call.build.display().to_string(),
            ]);
        }
    }
    args.push("-DCMAKE_EXPORT_COMPILE_COMMANDS=ON".into());
    if fresh && call.preset.is_none() {
        let generator = call
            .generator
            .clone()
            .or_else(|| ninja.then(|| "Ninja".to_string()));
        let multi = match &generator {
            Some(g) => is_multi_config(g),
            None => default_is_multi_config(windows),
        };
        if let Some(g) = generator {
            args.extend(["-G".into(), g]);
        }
        if !multi {
            let build_type = call.config.as_deref().unwrap_or(DEFAULT_CONFIG);
            args.push(format!("-DCMAKE_BUILD_TYPE={build_type}"));
        }
    }
    args
}

/// What builds: the arguments after `cmake`. `target`: the target, or
/// everything; `jobs`: how many at once, where the environment does not
/// say (`CMAKE_BUILD_PARALLEL_LEVEL`).
pub fn build_args(call: &Call, target: Option<&str>, jobs: Option<usize>) -> Vec<String> {
    let mut args: Vec<String> = vec!["--build".into()];
    match &call.build_preset {
        Some(preset) => args.extend(["--preset".into(), preset.clone()]),
        None => args.push(call.build.display().to_string()),
    }
    if let Some(t) = target {
        args.extend(["--target".into(), t.to_string()]);
    }
    if call.build_preset.is_none() || call.config.is_some() {
        let config = call.config.as_deref().unwrap_or(DEFAULT_CONFIG);
        args.extend(["--config".into(), config.to_string()]);
    }
    if let Some(n) = jobs {
        args.extend(["--parallel".into(), n.to_string()]);
    }
    args
}

/// What runs CTest: the arguments after `ctest`.
pub fn ctest_args(call: &Call) -> Vec<String> {
    let mut args = vec!["--test-dir".to_string(), call.build.display().to_string()];
    let config = call.config.as_deref().unwrap_or(DEFAULT_CONFIG);
    args.extend(["-C".into(), config.to_string()]);
    args.extend(call.args.iter().cloned());
    args
}

/// Whether the folder must be configured before anything else: it has no
/// cache, or no reply of the file API (WEEP's query is new to it).
pub fn needs_configure(build: &Path) -> bool {
    !build.join("CMakeCache.txt").is_file() || !api::has_reply(build)
}

/// The cargo `compiler-artifact` message the debugger's build reads for
/// the executable `exe` of target `target` (`weep_run::cargo::parse_message`
/// and `pick`: a `bin` that is no test).
pub fn artifact_message(target: &str, exe: &Path, source: &Path) -> String {
    serde_json::json!({
        "reason": "compiler-artifact",
        "package_id": format!("{target} (cmake)"),
        "manifest_path": source.join("CMakeLists.txt").display().to_string(),
        "target": {"name": target, "kind": ["bin"]},
        "profile": {"test": false},
        "executable": exe.display().to_string(),
        "filenames": [exe.display().to_string()],
        "fresh": false,
    })
    .to_string()
}

/// The target a call builds, once the folder is configured: its own, or
/// the executable that compiles its file.
pub fn target_of(call: &Call, reply: &Reply) -> Result<Option<String>, String> {
    if let Some(t) = &call.target {
        return Ok(Some(t.clone()));
    }
    let Some(file) = &call.file else {
        return Ok(None);
    };
    let config = reply
        .config(call.config.as_deref())
        .ok_or("the build folder's reply has no configuration")?;
    config
        .executable_of(file)
        .map(|t| Some(t.name.clone()))
        .ok_or_else(|| {
            format!(
                "No executable target of the CMake project compiles {}",
                file.display()
            )
        })
}

/// The executable target `name` builds.
pub fn executable(reply: &Reply, config: Option<&str>, name: &str) -> Result<PathBuf, String> {
    let config = reply
        .config(config)
        .ok_or("the build folder's reply has no configuration")?;
    let target = config
        .target(name)
        .ok_or_else(|| format!("The CMake project has no target '{name}'"))?;
    target
        .executable()
        .map(Path::to_path_buf)
        .ok_or_else(|| format!("'{name}' is not an executable target ({:?})", target.kind))
}

/// Whether `name` is a program on `PATH`.
fn on_path(name: &str) -> bool {
    let Some(path) = std::env::var_os("PATH") else {
        return false;
    };
    std::env::split_paths(&path).any(|dir| {
        dir.join(name).is_file() || (cfg!(windows) && dir.join(format!("{name}.exe")).is_file())
    })
}

/// The launcher, when `args` (the program's arguments, without its own
/// name) start with [`FLAG`]: what it did, as an exit code. `None`: the
/// arguments are not the launcher's, and WEEP goes on.
pub fn main(args: &[OsString]) -> Option<i32> {
    if args.first().is_none_or(|a| a != FLAG) {
        return None;
    }
    let strings: Vec<String> = args
        .iter()
        .map(|a| a.to_string_lossy().into_owned())
        .collect();
    let Some(call) = Call::parse(&strings) else {
        eprintln!(
            "weep: the arguments after {FLAG} do not read: {}",
            strings.join(" ")
        );
        return Some(2);
    };
    Some(match run(&call) {
        Ok(code) => code,
        Err(e) => {
            eprintln!("{e}");
            1
        }
    })
}

/// Prints a step's command line, as cargo prints its own.
fn say(program: &str, args: &[String]) {
    let mut out = std::io::stdout();
    let _ = writeln!(out, "{program} {}", args.join(" "));
    let _ = out.flush();
}

/// On Windows, a step without a console window of its own. The release
/// WEEP is a GUI program, so the launcher (WEEP's own program) has no
/// console to hand on: without this every `cmake`, `ctest` and the target
/// would open one. Its output still goes to the launcher's pipes.
pub(crate) fn no_window(command: &mut Command) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    #[cfg(not(windows))]
    let _ = command;
}

/// Runs a step, its output passed through; its exit code.
fn step(program: &str, args: &[String], dir: &Path) -> Result<i32, String> {
    say(program, args);
    let mut command = Command::new(program);
    command.args(args).current_dir(dir);
    no_window(&mut command);
    let status = command
        .status()
        .map_err(|e| format!("{program} could not start: {e}"))?;
    Ok(status.code().unwrap_or(1))
}

/// The call's work; an `Err` is said on standard error.
pub fn run(call: &Call) -> Result<i32, String> {
    if call.action == Action::CtestList {
        let ctest = ctest_program(Reply::read(&call.build).ok().as_ref());
        println!("{}", crate::discovered::list(&ctest, &call.args)?);
        return Ok(0);
    }
    if let Some(of) = &call.coverage_of {
        cover::before_configure(call, of)?;
    }
    let fresh = !call.build.join("CMakeCache.txt").is_file();
    if call.preset.is_none() {
        std::fs::create_dir_all(&call.build)
            .map_err(|e| format!("Cannot make {}: {e}", call.build.display()))?;
        api::write_query(&call.build).map_err(|e| format!("Cannot write CMake's query: {e}"))?;
    } else if call.build.is_dir() {
        // A preset's folder is CMake's to make; once it is there the query
        // goes in before the next configure.
        let _ = api::write_query(&call.build);
    }
    // The instrumented build is configured each time: it follows the user's
    // folder, whose settings may have changed.
    if call.action == Action::Configure
        || call.coverage_of.is_some()
        || needs_configure(&call.build)
    {
        if call.preset.is_some() && !call.build.is_dir() {
            // The query must be in place before CMake configures: make the
            // preset's folder now.
            let _ = std::fs::create_dir_all(&call.build);
            let _ = api::write_query(&call.build);
        }
        let named = ["VCINSTALLDIR", "VSINSTALLDIR", "CC", "CXX"]
            .iter()
            .any(|v| std::env::var_os(v).is_some_and(|v| !v.is_empty()));
        let ninja = use_ninja(on_path("ninja"), cfg!(windows), named);
        let args = match &call.coverage_of {
            Some(of) => cover::configure_args(call, of, ninja),
            None => configure_args(call, fresh, ninja, cfg!(windows)),
        };
        let code = step("cmake", &args, &call.source)?;
        if code != 0 || call.action == Action::Configure {
            return Ok(code);
        }
    }
    let reply = Reply::read(&call.build)?;
    let target = match call.action {
        Action::Ctest => None,
        _ => target_of(call, &reply)?,
    };
    let jobs = std::env::var_os("CMAKE_BUILD_PARALLEL_LEVEL")
        .is_none()
        .then(|| std::thread::available_parallelism().map_or(1, |n| n.get()));
    let code = step(
        "cmake",
        &build_args(call, target.as_deref(), jobs),
        &call.source,
    )?;
    if code != 0 {
        return Ok(code);
    }
    // The build may have configured again (a changed CMakeLists.txt): the
    // newest reply names the artifacts.
    let reply = Reply::read(&call.build).unwrap_or(reply);
    let mut out = std::io::stdout();
    match call.action {
        Action::Configure | Action::Build | Action::CtestList => Ok(0),
        Action::Artifact => {
            let name = target.ok_or("Name a target to debug")?;
            let exe = executable(&reply, call.config.as_deref(), &name)?;
            let _ = writeln!(out, "{}", artifact_message(&name, &exe, &call.source));
            let _ = out.flush();
            Ok(0)
        }
        Action::Run => {
            let name = target.ok_or("Name a target to run")?;
            let exe = executable(&reply, call.config.as_deref(), &name)?;
            if call.markers {
                let _ = writeln!(out, "{BUILT}");
            }
            say(&exe.display().to_string(), &call.args);
            hand_over(&exe, &call.args)
        }
        Action::Ctest => {
            let ctest = ctest_program(Some(&reply));
            if call.markers {
                let _ = writeln!(out, "{BUILT}");
            }
            let args = ctest_args(call);
            say("ctest", &args);
            hand_over(&ctest, &args)
        }
    }
}

/// The `ctest` that goes with the CMake of a reply, else the one on `PATH`.
fn ctest_program(reply: Option<&Reply>) -> PathBuf {
    reply
        .and_then(|r| r.ctest.clone())
        .filter(|p| p.is_file())
        .unwrap_or_else(|| PathBuf::from("ctest"))
}

/// Runs `program` in the launcher's place: on Unix the process becomes it
/// (signals, a stop and the exit code are the program's own), elsewhere
/// it runs as a child and its exit code is the launcher's.
fn hand_over(program: &Path, args: &[String]) -> Result<i32, String> {
    let _ = std::io::stdout().flush();
    let mut command = Command::new(program);
    command.args(args);
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        let error = command.exec();
        Err(format!("{}: {error}", program.display()))
    }
    #[cfg(not(unix))]
    {
        no_window(&mut command);
        let status = command
            .status()
            .map_err(|e| format!("{}: {e}", program.display()))?;
        Ok(status.code().unwrap_or(1))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn call(action: Action) -> Call {
        Call::new(action, "/w".into(), "/w/build".into())
    }

    fn words(args: &[String]) -> String {
        args.join(" ")
    }

    #[test]
    fn a_new_folder_of_weeps_own_takes_ninja_and_debug() {
        let c = call(Action::Run);
        assert_eq!(
            words(&configure_args(&c, true, true, false)),
            "-S /w -B /w/build -DCMAKE_EXPORT_COMPILE_COMMANDS=ON -G Ninja -DCMAKE_BUILD_TYPE=Debug"
        );
        // No Ninja: CMake's default generator, one configuration off
        // Windows, Visual Studio's several on it.
        assert_eq!(
            words(&configure_args(&c, true, false, false)),
            "-S /w -B /w/build -DCMAKE_EXPORT_COMPILE_COMMANDS=ON -DCMAKE_BUILD_TYPE=Debug"
        );
        assert_eq!(
            words(&configure_args(&c, true, false, true)),
            "-S /w -B /w/build -DCMAKE_EXPORT_COMPILE_COMMANDS=ON"
        );
        // A folder configured before keeps its generator and build type.
        assert_eq!(
            words(&configure_args(&c, false, true, false)),
            "-S /w -B /w/build -DCMAKE_EXPORT_COMPILE_COMMANDS=ON"
        );
        // A row's own generator and configuration.
        let mut own = call(Action::Build);
        own.generator = Some("Ninja Multi-Config".into());
        own.config = Some("Release".into());
        assert_eq!(
            words(&configure_args(&own, true, true, false)),
            "-S /w -B /w/build -DCMAKE_EXPORT_COMPILE_COMMANDS=ON -G Ninja Multi-Config"
        );
        own.generator = Some("Unix Makefiles".into());
        assert!(
            words(&configure_args(&own, true, true, false)).ends_with("-DCMAKE_BUILD_TYPE=Release")
        );
        // A preset says the rest itself.
        let mut preset = call(Action::Run);
        preset.preset = Some("dev".into());
        assert_eq!(
            words(&configure_args(&preset, true, true, true)),
            "--preset dev -S /w -DCMAKE_EXPORT_COMPILE_COMMANDS=ON"
        );
    }

    #[test]
    fn generators_with_several_configurations() {
        for g in ["Visual Studio 17 2022", "Xcode", "Ninja Multi-Config"] {
            assert!(is_multi_config(g), "{g}");
        }
        for g in [
            "Ninja",
            "Unix Makefiles",
            "NMake Makefiles",
            "MinGW Makefiles",
        ] {
            assert!(!is_multi_config(g), "{g}");
        }
        assert!(default_is_multi_config(true) && !default_is_multi_config(false));
        assert!(use_ninja(true, false, false));
        assert!(
            !use_ninja(true, true, false),
            "no developer prompt on Windows"
        );
        assert!(use_ninja(true, true, true));
        assert!(!use_ninja(false, false, true));
    }

    #[test]
    fn a_build_names_its_target_and_configuration() {
        let c = call(Action::Run);
        assert_eq!(
            words(&build_args(&c, Some("hello"), Some(8))),
            "--build /w/build --target hello --config Debug --parallel 8"
        );
        assert_eq!(
            words(&build_args(&c, None, None)),
            "--build /w/build --config Debug"
        );
        let mut preset = call(Action::Build);
        preset.build_preset = Some("dev-build".into());
        assert_eq!(
            words(&build_args(&preset, Some("t"), None)),
            "--build --preset dev-build --target t"
        );
        preset.config = Some("Release".into());
        assert!(words(&build_args(&preset, None, None)).ends_with("--config Release"));
        let mut ctest = call(Action::Ctest);
        ctest.args = vec!["-R".into(), "^unit$".into()];
        assert_eq!(
            words(&ctest_args(&ctest)),
            "--test-dir /w/build -C Debug -R ^unit$"
        );
    }

    #[test]
    fn the_debuggers_build_reads_the_executable_as_cargos_artifact() {
        let exe = if cfg!(windows) {
            PathBuf::from(r"C:\w\build\hello.exe")
        } else {
            PathBuf::from("/w/build/hello")
        };
        let line = artifact_message("hello", &exe, Path::new("/w"));
        let v: serde_json::Value = serde_json::from_str(&line).unwrap();
        assert_eq!(v["reason"], "compiler-artifact");
        assert_eq!(v["target"]["kind"][0], "bin");
        assert_eq!(v["executable"], exe.display().to_string());
        assert!(!line.contains('\n'));
    }

    #[test]
    fn only_the_flag_makes_the_launcher() {
        assert_eq!(main(&[]), None);
        assert_eq!(main(&["--theme".into(), "x".into()]), None);
        assert_eq!(main(&["--weep-test-runner".into()]), None);
        assert_eq!(main(&[FLAG.into(), "fly".into()]), Some(2));
        assert!(!program().as_os_str().is_empty());
    }
}
