//! The launcher, the file API's reply, the project's tree and the
//! messages against the real CMake and a real compiler. Skipped with a
//! message where `cmake` or a C compiler is not on `PATH`:
//!
//! ```text
//! cargo test -p weep-cmake --no-run
//! nix-shell -p cmake ninja gcc --run 'HOME=<scratch> target/debug/deps/real-<hash>'
//! ```

use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use weep_cargo::build::{ActionKind, Icon};
use weep_cmake::{folder, launcher, messages, project, Action, Call, Reply, TargetKind};

const LAUNCHER: &str = env!("CARGO_BIN_EXE_weep-cmake-launcher");

/// Whether CMake and a compiler are here; says why not.
fn tools() -> bool {
    let ok = |program: &str, arg: &str| {
        Command::new(program)
            .arg(arg)
            .output()
            .is_ok_and(|o| o.status.success())
    };
    let cmake = ok("cmake", "--version");
    let cc = ok("cc", "--version")
        || ok("gcc", "--version")
        || ok("clang", "--version")
        || (cfg!(windows) && visual_cpp());
    if !(cmake && cc) {
        eprintln!("skipped: cmake and a C compiler are not on PATH (nix-shell -p cmake ninja gcc)");
    }
    cmake && cc
}

/// On Windows, whether a Visual Studio with its C++ tools is installed:
/// outside a developer prompt no compiler is on `PATH`, and CMake's Visual
/// Studio generator finds MSVC through `vswhere`'s instances itself.
fn visual_cpp() -> bool {
    let Some(x86) = std::env::var_os("ProgramFiles(x86)") else {
        return false;
    };
    let vswhere = Path::new(&x86).join(r"Microsoft Visual Studio\Installer\vswhere.exe");
    Command::new(vswhere)
        .args([
            "-products",
            "*",
            "-requires",
            "Microsoft.VisualStudio.Component.VC.Tools.x86.x64",
            "-property",
            "installationPath",
        ])
        .output()
        .is_ok_and(|o| o.status.success() && !o.stdout.trim_ascii().is_empty())
}

fn write(root: &Path, files: &[(&str, &str)]) {
    for (name, text) in files {
        let path = root.join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }
}

fn launch(call: &Call) -> Output {
    Command::new(LAUNCHER)
        .args(call.to_args())
        .current_dir(&call.source)
        .output()
        .unwrap()
}

fn text(out: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    )
}

const HELLO: &[(&str, &str)] = &[
    (
        "CMakeLists.txt",
        "cmake_minimum_required(VERSION 3.20)\nproject(demo C CXX)\nadd_library(mathlib STATIC src/math.c)\nadd_executable(hello src/main.cpp)\ntarget_link_libraries(hello PRIVATE mathlib)\nif(NOT MSVC)\n  target_compile_options(hello PRIVATE -Wall)\nendif()\nenable_testing()\nadd_test(NAME hello_runs COMMAND hello)\nadd_test(NAME fails COMMAND hello --fail)\n",
    ),
    ("src/math.c", "int add(int a, int b) { return a + b; }\n"),
    (
        "src/main.cpp",
        "#include <cstdio>\n#include <cstring>\nextern \"C\" int add(int, int);\nint main(int argc, char **argv) {\n  int unused;\n  std::printf(\"sum %d\\n\", add(1, 2));\n  return argc > 1 && std::strcmp(argv[1], \"--fail\") == 0;\n}\n",
    ),
];

#[test]
fn a_target_is_configured_built_and_run_in_one_call() {
    if !tools() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    write(root, HELLO);
    // Before anything ran: the project and WEEP's own folder, no targets.
    let loaded = project::load(root).unwrap();
    let tree = loaded.tree(&Value::Null);
    assert_eq!(tree[0].label, "demo");
    assert_eq!(tree[0].note, "build, not configured yet");
    let build = folder::decide_at(root, None);
    assert_eq!(build.path, root.join("build"));
    assert!(
        !build.path.exists(),
        "reading started nothing and wrote nothing"
    );

    let mut call = Call::new(Action::Run, root.to_path_buf(), build.path.clone());
    call.target = Some("hello".into());
    call.markers = true;
    call.args = vec!["x".into()];
    let out = launch(&call);
    let said = text(&out);
    assert!(out.status.success(), "{said}");
    assert!(said.contains("sum 3"), "{said}");
    assert!(said.contains(weep_cmake::call::BUILT), "{said}");
    // It configured first, with compile_commands.json for clangd.
    assert!(
        said.contains("-DCMAKE_EXPORT_COMPILE_COMMANDS=ON"),
        "{said}"
    );
    // Only the Makefile and Ninja generators write it: Visual Studio's, CMake's
    // default on Windows outside a developer prompt, ignores the variable.
    if !cfg!(windows) || said.contains("-G Ninja") {
        assert!(build.path.join("compile_commands.json").is_file());
    }
    assert!(weep_cmake::api::query_file(&build.path).is_file());
    // GCC's or Clang's warning, read as a problem in its file and line.
    let mut reader = messages::Reader::new(root, &build.path);
    let found: Vec<_> = said.lines().flat_map(|l| reader.feed(l)).collect();
    if !cfg!(windows) {
        let warning = found
            .iter()
            .find(|d| d.message.contains("unused"))
            .unwrap_or_else(|| panic!("no warning read from:\n{said}"));
        let span = warning.primary_span().unwrap();
        assert!(span.file_name.ends_with("main.cpp"), "{}", span.file_name);
        assert_eq!(span.line_start, 5);
        assert_eq!(warning.code.as_deref(), Some("compiler::-Wunused-variable"));
    }

    // The reply: the targets with their kinds, sources and artifacts.
    let reply = Reply::read(&build.path).unwrap();
    assert!(!reply.multi_config || cfg!(windows));
    let config = reply.config(Some("Debug")).unwrap();
    let hello = config.target("hello").unwrap();
    assert_eq!(hello.kind, TargetKind::Executable);
    assert!(hello.executable().unwrap().is_file());
    assert_eq!(hello.defined_at.as_ref().map(|(_, l)| *l), Some(4));
    assert!(
        hello.links.iter().any(|l| l == "mathlib"),
        "{:?}",
        hello.links
    );
    assert_eq!(
        config.target("mathlib").unwrap().kind,
        TargetKind::StaticLibrary
    );
    assert_eq!(
        config
            .executable_of(&root.join("src/main.cpp"))
            .map(|t| t.name.as_str()),
        Some("hello")
    );
    assert!(config.executable_of(&root.join("src/math.c")).is_none());

    // Read again, the tree has the targets and what they start.
    let loaded = project::load(root).unwrap();
    let tree = loaded.tree(&Value::Null);
    let top = &tree[0];
    assert_eq!(top.note, "build");
    let rows: Vec<(&str, Option<Icon>)> = top
        .children
        .iter()
        .map(|n| (n.label.as_str(), n.icon))
        .collect();
    assert_eq!(
        rows,
        [
            ("hello", Some(Icon::Program)),
            ("mathlib", Some(Icon::Library)),
            ("CTest", Some(Icon::Test))
        ]
    );
    let hello_node = &top.children[0];
    let kinds: Vec<(&str, ActionKind)> = hello_node
        .actions
        .iter()
        .map(|a| (a.id.as_ref(), a.kind))
        .collect();
    assert_eq!(
        kinds,
        [
            ("run", ActionKind::Run),
            ("debug", ActionKind::Debug),
            ("build", ActionKind::Run)
        ]
    );
    let run = loaded.launch(&Value::Null, "target:hello", "run").unwrap();
    assert_eq!(run.row["type"], "weep.cmake");
    assert_eq!(run.row["target"], "hello");
    assert!(run.debug);
    assert!(loaded
        .launch(&Value::Null, "target:mathlib", "run")
        .is_none());
    assert!(loaded
        .launch(&Value::Null, "target:mathlib", "build")
        .is_some());

    // The debugger's build: the executable as cargo's artifact message.
    let mut artifact = Call::new(Action::Artifact, root.to_path_buf(), build.path.clone());
    artifact.file = Some(root.join("src/main.cpp"));
    let out = launch(&artifact);
    assert!(out.status.success(), "{}", text(&out));
    let line = String::from_utf8_lossy(&out.stdout)
        .lines()
        .find(|l| l.starts_with('{'))
        .map(str::to_string)
        .unwrap();
    let v: Value = serde_json::from_str(&line).unwrap();
    assert_eq!(v["target"]["name"], "hello");
    assert!(Path::new(v["executable"].as_str().unwrap()).is_file());

    // CTest after a build of everything; a failing test fails the run.
    let mut ctest = Call::new(Action::Ctest, root.to_path_buf(), build.path.clone());
    ctest.args = vec!["-R".into(), weep_cmake::rows::exact("hello_runs")];
    let out = launch(&ctest);
    assert!(out.status.success(), "{}", text(&out));
    assert!(text(&out).contains("hello_runs"), "{}", text(&out));
    ctest.args = vec!["-R".into(), "^fails$".into()];
    assert!(!launch(&ctest).status.success());
}

#[test]
fn a_broken_build_and_a_broken_configure_are_problems() {
    if !tools() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    write(
        root,
        &[
            ("CMakeLists.txt", "cmake_minimum_required(VERSION 3.20)\nproject(broken C)\nadd_executable(bad bad.c)\n"),
            ("bad.c", "int main(void) {\n  return missing;\n}\n"),
        ],
    );
    let build = folder::own(root);
    let mut call = Call::new(Action::Build, root.to_path_buf(), build.clone());
    call.target = Some("bad".into());
    let out = launch(&call);
    assert!(!out.status.success());
    let mut reader = messages::Reader::new(root, &build);
    let said = text(&out);
    let found: Vec<_> = said.lines().flat_map(|l| reader.feed(l)).collect();
    let error = found
        .iter()
        .find(|d| d.level.is_error())
        .unwrap_or_else(|| panic!("no error read from:\n{said}"));
    let span = error.primary_span().unwrap();
    assert!(span.file_name.ends_with("bad.c"), "{}", span.file_name);
    assert_eq!(span.line_start, 2);

    // CMake's own error, at its line of the CMakeLists.txt.
    write(
        root,
        &[(
            "CMakeLists.txt",
            "cmake_minimum_required(VERSION 3.20)\nproject(broken C)\nadd_executable(bad gone.c)\n",
        )],
    );
    let configure = Call::new(Action::Configure, root.to_path_buf(), build.clone());
    let out = launch(&configure);
    assert!(!out.status.success());
    let said = text(&out);
    let mut reader = messages::Reader::new(root, &build);
    let mut found: Vec<_> = said.lines().flat_map(|l| reader.feed(l)).collect();
    found.extend(reader.finish());
    let error = found
        .iter()
        .find(|d| d.code.as_deref() == Some("cmake::"))
        .unwrap_or_else(|| panic!("no CMake error read from:\n{said}"));
    let span = error.primary_span().unwrap();
    assert_eq!(PathBuf::from(&span.file_name), root.join("CMakeLists.txt"));
    assert_eq!(span.line_start, 3);
    assert!(error.message.contains("gone.c"), "{}", error.message);
}

#[test]
fn a_preset_and_a_folder_the_user_configured_are_used() {
    if !tools() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    write(root, HELLO);
    // A folder the user configured by hand, without WEEP's query.
    let mine = root.join("mybuild");
    let status = Command::new("cmake")
        .args(["-S", ".", "-B", "mybuild"])
        .current_dir(root)
        .output()
        .unwrap();
    assert!(status.status.success(), "{}", text(&status));
    let decided = folder::decide_at(root, None);
    assert_eq!(decided.path, mine);
    assert_eq!(decided.origin, folder::Origin::Configured);
    assert!(launcher::needs_configure(&mine), "no reply for WEEP yet");
    let mut call = Call::new(Action::Build, root.to_path_buf(), mine.clone());
    call.target = Some("mathlib".into());
    let out = launch(&call);
    assert!(out.status.success(), "{}", text(&out));
    assert!(!launcher::needs_configure(&mine));
    assert!(Reply::read(&mine).is_ok());

    // Presets win: the preset's folder, configured through it.
    write(
        root,
        &[(
            "CMakePresets.json",
            r#"{"version": 3, "configurePresets": [
                {"name": "dev", "binaryDir": "${sourceDir}/out/${presetName}",
                 "cacheVariables": {"CMAKE_BUILD_TYPE": "Debug"}}],
               "buildPresets": [{"name": "dev-build", "configurePreset": "dev"}]}"#,
        )],
    );
    let decided = folder::decide_at(root, None);
    assert_eq!(decided.path, root.join("out/dev"));
    let mut call = Call::new(Action::Run, root.to_path_buf(), decided.path.clone());
    call.preset = Some("dev".into());
    call.build_preset = Some("dev-build".into());
    call.target = Some("hello".into());
    let out = launch(&call);
    assert!(out.status.success(), "{}", text(&out));
    assert!(text(&out).contains("--preset dev"), "{}", text(&out));
    assert!(text(&out).contains("sum 3"), "{}", text(&out));
    assert!(Reply::read(&root.join("out/dev")).is_ok());
    let loaded = project::load(root).unwrap();
    let tree = loaded.tree(&Value::Null);
    assert_eq!(tree[0].note, "out/dev");
    assert_eq!(tree[0].children[0].label, "Configure Presets");
    assert_eq!(tree[0].children[1].label, "Build Presets");
    assert_eq!(tree[0].children[2].label, "hello");
}
