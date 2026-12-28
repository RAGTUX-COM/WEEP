//! Coverage of a CMake project's tests (`docs/c-cpp.md`, "Coverage"): an
//! instrumented build in a folder of its own beside the user's, and what
//! its programs counted as per-line hits.
//!
//! - **The folder** ([`folder`]): the user's build folder's name with
//!   [`SUFFIX`]. The user's own is read for its settings
//!   ([`carried`]) and never written to or configured. A `.gitignore` of
//!   WEEP's in the new folder keeps it out of version control, and
//!   [`crate::folder`] never takes it for the project's.
//! - **The flags** ([`MODULE`]): a CMake file every `project()` includes
//!   (`CMAKE_PROJECT_INCLUDE`), which adds the compiler's own coverage
//!   options to the directory. So a preset's flags and the project's stay
//!   as they are, with every generator. GCC: `--coverage`. Clang:
//!   `-fprofile-instr-generate -fcoverage-mapping`. Any other compiler
//!   (MSVC) is refused there, which ends the configure.
//! - **The launcher** ([`crate::launcher`]) configures, builds and runs it
//!   as any other call, told by `--coverage-of` ([`before_configure`],
//!   [`configure_args`]).
//! - **The result** ([`Covering::read`]): GCC's through the compiler's
//!   `gcov` as JSON (GCC 9 and later), Clang's through its `llvm-profdata`
//!   and `llvm-cov export --format=lcov` and `weep-cargo`'s lcov reader.
//!   A tool that is missing, or of another version than the compiler, is
//!   said with what installs it. Files outside the source folder and in
//!   either build folder (`FetchContent`'s) are left out.

use crate::api::{Config, Reply, TargetKind};
use crate::call::{Action, Call};
use crate::presets::Presets;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use weep_cargo::build::FileHits;
use weep_cargo::coverage::{parse_lcov, Branch, FileCoverage, Report};
use weep_cargo::project::file_hits;

/// What the instrumented build's folder has after the user's folder's name.
pub const SUFFIX: &str = "-weep-coverage";

/// WEEP's own files in that folder.
const OWN: &str = "weep-coverage";

/// The CMake file every `project()` of the instrumented build includes. It
/// writes the compiler it found to `weep-coverage/compiler.txt`, a value a
/// line: id, version, program, its `ar`, front end.
pub const MODULE: &str = r#"# Written by WEEP: this folder is the instrumented build of a coverage run.
foreach(WEEP_COVERAGE_LANG CXX C)
  set(WEEP_COVERAGE_ID "${CMAKE_${WEEP_COVERAGE_LANG}_COMPILER_ID}")
  if(WEEP_COVERAGE_ID AND NOT WEEP_COVERAGE_HAS_${WEEP_COVERAGE_LANG})
    set(WEEP_COVERAGE_HAS_${WEEP_COVERAGE_LANG} ON)
    set(WEEP_COVERAGE_VERSION "${CMAKE_${WEEP_COVERAGE_LANG}_COMPILER_VERSION}")
    set(WEEP_COVERAGE_FRONT "${CMAKE_${WEEP_COVERAGE_LANG}_COMPILER_FRONTEND_VARIANT}")
    if(NOT WEEP_COVERAGE_LINKS)
      file(WRITE "${CMAKE_BINARY_DIR}/weep-coverage/compiler.txt"
        "${WEEP_COVERAGE_ID}\n${WEEP_COVERAGE_VERSION}\n${CMAKE_${WEEP_COVERAGE_LANG}_COMPILER}\n${CMAKE_${WEEP_COVERAGE_LANG}_COMPILER_AR}\n${WEEP_COVERAGE_FRONT}\n")
    endif()
    if(WEEP_COVERAGE_ID STREQUAL "GNU" AND NOT WEEP_COVERAGE_VERSION VERSION_LESS 9)
      set(WEEP_COVERAGE_COMPILE --coverage -fprofile-abs-path -fprofile-update=prefer-atomic -O0)
      set(WEEP_COVERAGE_LINK --coverage)
    elseif(WEEP_COVERAGE_ID MATCHES "^(Apple)?Clang$" AND NOT WEEP_COVERAGE_FRONT STREQUAL "MSVC")
      set(WEEP_COVERAGE_COMPILE -fprofile-instr-generate -fcoverage-mapping)
      set(WEEP_COVERAGE_LINK -fprofile-instr-generate)
    else()
      message(FATAL_ERROR "WEEP measures coverage with GCC 9 or later, or Clang")
    endif()
    foreach(WEEP_COVERAGE_OPTION IN LISTS WEEP_COVERAGE_COMPILE)
      add_compile_options("$<$<COMPILE_LANGUAGE:${WEEP_COVERAGE_LANG}>:${WEEP_COVERAGE_OPTION}>")
    endforeach()
    if(NOT WEEP_COVERAGE_LINKS)
      set(WEEP_COVERAGE_LINKS ON)
      add_link_options(${WEEP_COVERAGE_LINK})
    endif()
  endif()
endforeach()
"#;

/// The instrumented build's folder beside the user's build folder.
pub fn folder(build: &Path) -> PathBuf {
    let mut name = build.file_name().unwrap_or_default().to_os_string();
    name.push(SUFFIX);
    build.with_file_name(name)
}

/// Whether `dir` is such a folder, by its name.
pub fn is_folder(dir: &Path) -> bool {
    dir.file_name()
        .is_some_and(|n| n.to_string_lossy().ends_with(SUFFIX))
}

fn own(build: &Path) -> PathBuf {
    build.join(OWN)
}

/// A setting of the user's build folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Setting {
    pub name: String,
    pub kind: String,
    pub value: String,
}

/// CMake's own variables that change what is built or found; the others
/// CMake works out again in a new folder.
const CMAKE_OWN: [&str; 26] = [
    "CMAKE_TOOLCHAIN_FILE",
    "CMAKE_PREFIX_PATH",
    "CMAKE_MODULE_PATH",
    "CMAKE_FIND_ROOT_PATH",
    "CMAKE_PROGRAM_PATH",
    "CMAKE_LIBRARY_PATH",
    "CMAKE_INCLUDE_PATH",
    "CMAKE_C_COMPILER",
    "CMAKE_CXX_COMPILER",
    "CMAKE_C_COMPILER_LAUNCHER",
    "CMAKE_CXX_COMPILER_LAUNCHER",
    "CMAKE_MAKE_PROGRAM",
    "CMAKE_C_FLAGS",
    "CMAKE_CXX_FLAGS",
    "CMAKE_C_FLAGS_DEBUG",
    "CMAKE_CXX_FLAGS_DEBUG",
    "CMAKE_EXE_LINKER_FLAGS",
    "CMAKE_SHARED_LINKER_FLAGS",
    "CMAKE_MODULE_LINKER_FLAGS",
    "CMAKE_C_STANDARD",
    "CMAKE_CXX_STANDARD",
    "CMAKE_POSITION_INDEPENDENT_CODE",
    "CMAKE_OSX_ARCHITECTURES",
    "CMAKE_OSX_DEPLOYMENT_TARGET",
    "CMAKE_OSX_SYSROOT",
    "CMAKE_SYSROOT",
];

/// A cache line's `NAME:TYPE=VALUE`.
fn entry(line: &str) -> Option<Setting> {
    if line.starts_with(['#', '/']) {
        return None;
    }
    let (name, rest) = match line.strip_prefix('"') {
        Some(quoted) => {
            let (name, rest) = quoted.split_once('"')?;
            (name, rest.strip_prefix(':')?)
        }
        None => line.split_once(':')?,
    };
    let (kind, value) = rest.split_once('=')?;
    Some(Setting {
        name: name.to_string(),
        kind: kind.to_string(),
        value: value.to_string(),
    })
}

/// The value of `name` in a `CMakeCache.txt`'s text.
fn cached(cache: &str, name: &str) -> Option<String> {
    cache
        .lines()
        .filter_map(entry)
        .find(|e| e.name == name)
        .map(|e| e.value)
        .filter(|v| !v.is_empty())
}

/// What the instrumented build takes from the user's folder: its options,
/// found packages, toolchain and flags, read from the text of its
/// `CMakeCache.txt`. Not what points into the folder itself (`build`).
pub fn carried(cache: &str, build: &Path) -> Vec<Setting> {
    let build = build.display().to_string().replace('\\', "/");
    cache
        .lines()
        .filter_map(entry)
        .filter(|e| !matches!(e.kind.as_str(), "INTERNAL" | "STATIC"))
        .filter(|e| !e.name.starts_with("CMAKE_") || CMAKE_OWN.contains(&e.name.as_str()))
        .filter(|e| !e.value.is_empty() && !e.value.ends_with("NOTFOUND"))
        .filter(|e| !e.value.replace('\\', "/").contains(&build))
        .collect()
}

/// `settings` as a script for `cmake -C`.
fn initial_cache(settings: &[Setting]) -> String {
    let mut out = String::from("# Written by WEEP: the settings of the project's own build.\n");
    for s in settings {
        let kind = match s.kind.as_str() {
            "BOOL" | "PATH" | "FILEPATH" => s.kind.as_str(),
            _ => "STRING",
        };
        out.push_str(&format!(
            "set({} [===[{}]===] CACHE {kind} \"\" FORCE)\n",
            s.name, s.value
        ));
    }
    out
}

/// What the instrumented folder is configured from, gathered from the
/// user's folder and the presets.
struct Basis {
    generator: Option<String>,
    script: String,
    /// Everything that, changed, asks for a folder configured anew.
    stamp: String,
}

fn basis(call: &Call, of: &Path) -> Basis {
    if let Some(preset) = &call.preset {
        let files: String = crate::presets::FILES
            .iter()
            .filter_map(|f| std::fs::read_to_string(call.source.join(f)).ok())
            .collect();
        return Basis {
            generator: None,
            script: String::new(),
            stamp: format!("{preset}\n{MODULE}\n{files}"),
        };
    }
    let cache = std::fs::read_to_string(of.join("CMakeCache.txt")).unwrap_or_default();
    let generator = cached(&cache, "CMAKE_GENERATOR").or_else(|| call.generator.clone());
    let script = initial_cache(&carried(&cache, of));
    Basis {
        stamp: format!("{generator:?}\n{MODULE}\n{script}"),
        generator,
        script,
    }
}

fn write(path: &Path, text: &str) -> Result<(), String> {
    if std::fs::read_to_string(path).is_ok_and(|t| t == text) {
        return Ok(());
    }
    std::fs::write(path, text).map_err(|e| format!("Cannot write {}: {e}", path.display()))
}

/// Readies the instrumented build's folder for its configure: WEEP's files
/// in it, and what an earlier run configured from other settings taken out.
/// `Err` where the folder holds something that is not WEEP's.
pub fn before_configure(call: &Call, of: &Path) -> Result<(), String> {
    let build = &call.build;
    let own = own(build);
    let empty = std::fs::read_dir(build).map_or(true, |mut d| d.next().is_none());
    if !empty && !own.is_dir() {
        return Err(format!(
            "{} is where WEEP builds for coverage, and holds something else",
            build.display()
        ));
    }
    std::fs::create_dir_all(&own).map_err(|e| format!("Cannot make {}: {e}", own.display()))?;
    let basis = basis(call, of);
    let stamp = own.join("stamp.txt");
    if std::fs::read_to_string(&stamp).ok().as_deref() != Some(&basis.stamp) {
        // Its own folder: another generator or compiler needs a new cache.
        let _ = std::fs::remove_file(build.join("CMakeCache.txt"));
        let _ = std::fs::remove_dir_all(build.join("CMakeFiles"));
    }
    write(&build.join(".gitignore"), "*\n")?;
    write(&own.join("instrument.cmake"), MODULE)?;
    write(&own.join("settings.cmake"), &basis.script)?;
    write(&stamp, &basis.stamp)
}

/// What configures the instrumented build: the arguments after `cmake`.
/// `ninja`: a new folder of WEEP's own takes Ninja
/// ([`crate::launcher::use_ninja`]).
pub fn configure_args(call: &Call, of: &Path, ninja: bool) -> Vec<String> {
    let own = own(&call.build);
    let mut args: Vec<String> = Vec::new();
    if let Some(preset) = &call.preset {
        args.extend(["--preset".into(), preset.clone()]);
    }
    // `-B` over the preset's own `binaryDir`.
    args.extend([
        "-S".into(),
        call.source.display().to_string(),
        "-B".into(),
        call.build.display().to_string(),
    ]);
    if call.preset.is_none() {
        args.extend([
            "-C".into(),
            own.join("settings.cmake").display().to_string(),
        ]);
        let generator = basis(call, of)
            .generator
            .or_else(|| ninja.then(|| "Ninja".to_string()));
        if let Some(g) = generator {
            args.extend(["-G".into(), g]);
        }
        let build_type = call
            .config
            .as_deref()
            .unwrap_or(crate::launcher::DEFAULT_CONFIG);
        args.push(format!("-DCMAKE_BUILD_TYPE={build_type}"));
    }
    args.push(format!(
        "-DCMAKE_PROJECT_INCLUDE:FILEPATH={}",
        own.join("instrument.cmake").display()
    ));
    args
}

/// The compiler the instrumented build found ([`MODULE`]'s file).
#[derive(Clone, Debug, PartialEq, Eq)]
struct Compiler {
    id: String,
    version: String,
    program: PathBuf,
    ar: PathBuf,
    front: String,
}

impl Compiler {
    fn read(build: &Path) -> Option<Compiler> {
        let text = std::fs::read_to_string(own(build).join("compiler.txt")).ok()?;
        let mut lines = text.lines().map(str::trim);
        let mut next = || lines.next().unwrap_or_default().to_string();
        Some(Compiler {
            id: next(),
            version: next(),
            program: next().into(),
            ar: next().into(),
            front: next(),
        })
        .filter(|c| !c.id.is_empty())
    }

    fn is_gcc(&self) -> bool {
        self.id == "GNU"
    }

    /// Why no coverage is measured with it; `None` where it is.
    fn refusal(&self) -> Option<String> {
        let what = match self.id.as_str() {
            "GNU" if major(&self.version).is_some_and(|m| m >= 9) => return None,
            "GNU" => format!("GCC {}, whose gcov writes no JSON", self.version),
            "Clang" | "AppleClang" if self.front != "MSVC" => return None,
            "Clang" => "clang-cl".to_string(),
            other => other.to_string(),
        };
        Some(format!(
            "Coverage of C and C++ is measured with GCC (9 or later) or Clang; this project is \
             built with {what}"
        ))
    }
}

fn major(version: &str) -> Option<u32> {
    version.split('.').next()?.trim().parse().ok()
}

/// The first version number in what a tool says of itself: `gcov (GCC)
/// 15.3.0`, `gcov (Ubuntu 13.2.0-4ubuntu3) 13.2.0` (the last word of the
/// line is the version), `  LLVM version 21.1.8`.
fn tool_major(text: &str) -> Option<u32> {
    if let Some(line) = text.lines().find(|l| l.contains("LLVM version")) {
        return major(line.split("LLVM version").nth(1)?.trim());
    }
    let first = text.lines().next()?;
    first
        .split_whitespace()
        .rev()
        .find(|w| w.starts_with(|c: char| c.is_ascii_digit()) && w.contains('.'))
        .and_then(major)
}

/// `tool`'s file name beside a compiler's program named `name`, its prefix
/// and version kept: `x86_64-linux-gnu-g++-13` gives
/// `x86_64-linux-gnu-gcov-13`, `llvm-ar-18` gives `llvm-cov-18`.
fn beside(name: &str, tool: &str) -> Option<String> {
    [
        "gcc-ar", "llvm-ar", "clang++", "clang", "g++", "gcc", "c++", "cc",
    ]
    .iter()
    .find_map(|word| {
        let at = name.rfind(word)?;
        Some(format!("{}{tool}{}", &name[..at], &name[at + word.len()..]))
    })
}

struct Output {
    ok: bool,
    stdout: Vec<u8>,
    stderr: String,
}

fn output(program: &Path, args: &[String], dir: &Path) -> Result<Output, String> {
    let mut command = std::process::Command::new(program);
    command
        .args(args)
        .current_dir(dir)
        .stdin(std::process::Stdio::null());
    crate::launcher::no_window(&mut command);
    let out = command
        .output()
        .map_err(|e| format!("{}: {e}", program.display()))?;
    Ok(Output {
        ok: out.status.success(),
        stdout: out.stdout,
        stderr: String::from_utf8_lossy(&out.stderr).trim().to_string(),
    })
}

/// Where `tool` may be for `compiler`, likeliest first: beside its `ar` and
/// itself (under its own name there), where the compiler says, on `PATH`
/// with the compiler's version in its name and without; on macOS also
/// Xcode's.
fn candidates(compiler: &Compiler, tool: &str, dir: &Path) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = Vec::new();
    let resolved = compiler.program.canonicalize().ok();
    for program in [
        Some(&compiler.ar),
        Some(&compiler.program),
        resolved.as_ref(),
    ]
    .into_iter()
    .flatten()
    {
        let name = program
            .file_name()
            .map(|n| n.to_string_lossy().into_owned());
        if let Some(name) = name.and_then(|n| beside(&n, tool)) {
            out.push(program.with_file_name(name));
        }
    }
    let first_line = |program: &Path, args: &[String]| {
        let said = output(program, args, dir).ok().filter(|o| o.ok)?;
        let text = String::from_utf8_lossy(&said.stdout).trim().to_string();
        Some(PathBuf::from(text)).filter(|p| p.is_absolute())
    };
    out.extend(first_line(
        &compiler.program,
        &[format!("-print-prog-name={tool}")],
    ));
    if cfg!(target_os = "macos") {
        out.extend(first_line(
            Path::new("xcrun"),
            &["-f".into(), tool.to_string()],
        ));
    }
    let path = std::env::var_os("PATH").unwrap_or_default();
    let version = major(&compiler.version).unwrap_or(0);
    for name in [format!("{tool}-{version}"), tool.to_string()] {
        for dir in std::env::split_paths(&path) {
            out.push(dir.join(&name));
            if cfg!(windows) {
                out.push(dir.join(format!("{name}.exe")));
            }
        }
    }
    out.retain(|p| p.is_file());
    out
}

/// What installs `tool`.
fn install_line(tool: &str, version: &str) -> String {
    let v = major(version).map(|v| v.to_string()).unwrap_or_default();
    if tool == "gcov" {
        return format!(
            "gcov comes with GCC: install the package of this compiler whole (Debian and Ubuntu: \
             sudo apt install gcc-{v}; Fedora: sudo dnf install gcc)"
        );
    }
    if cfg!(target_os = "macos") {
        return format!("{tool} comes with Xcode's tools: xcode-select --install");
    }
    format!(
        "{tool} comes with LLVM, of the compiler's version (Debian and Ubuntu: sudo apt install \
         llvm-{v}; Fedora: sudo dnf install llvm)"
    )
}

/// `tool` for `compiler`: the first found of its major version (Apple's
/// Clang counts its own, so any). The error names what installs it.
fn find_tool(compiler: &Compiler, tool: &str, dir: &Path) -> Result<PathBuf, String> {
    let wanted = major(&compiler.version).filter(|_| compiler.id != "AppleClang");
    let mut other = None;
    for path in candidates(compiler, tool, dir) {
        let Ok(said) = output(&path, &["--version".into()], dir) else {
            continue;
        };
        let has = tool_major(&String::from_utf8_lossy(&said.stdout));
        if !said.ok || has.is_none() {
            continue;
        }
        if wanted.is_none() || has == wanted {
            return Ok(path);
        }
        other.get_or_insert((path, has.unwrap_or(0)));
    }
    let line = install_line(tool, &compiler.version);
    Err(match other {
        Some((path, has)) => format!(
            "{} is version {has}, the compiler ({}) {}. {line}",
            path.display(),
            compiler.program.display(),
            compiler.version
        ),
        None => format!("{tool} was not found. {line}"),
    })
}

/// A coverage run of a call, readied: what to start, and what reads its
/// result.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Covering {
    /// The launcher's call: `call`'s tests in the instrumented folder.
    pub call: Call,
    /// The environment its programs need beside the row's.
    pub env: Vec<(String, String)>,
    /// The user's own build folder.
    of: PathBuf,
}

/// A run's lines, with what measured them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Measured {
    pub files: Vec<FileHits>,
    pub through: String,
}

impl Covering {
    /// The coverage run of `call` (a target's run, or CTest's). Reads
    /// files only.
    pub fn new(call: &Call) -> Covering {
        let of = call.build.clone();
        let build = folder(&of);
        let mut covering = call.clone();
        // A build preset builds in its configure preset's folder: what it
        // says of the configuration is taken, the rest is not.
        if let Some(preset) = covering.build_preset.take() {
            let presets = Presets::read(&call.source).unwrap_or_default();
            covering.config = covering
                .config
                .or_else(|| presets.configuration_of_build(&preset));
        }
        covering.markers = true;
        covering.coverage_of = Some(of.clone());
        let profiles = own(&build).join("profiles").join("%p-%m.profraw");
        covering.build = build;
        Covering {
            call: covering,
            env: vec![("LLVM_PROFILE_FILE".into(), profiles.display().to_string())],
            of,
        }
    }

    fn profiles(&self) -> PathBuf {
        own(&self.call.build).join("profiles")
    }

    /// Takes out what an earlier run counted.
    pub fn clear(&self) {
        let _ = std::fs::remove_dir_all(self.profiles());
        let _ = std::fs::remove_file(own(&self.call.build).join("compiler.txt"));
        for file in files_under(&self.call.build, "gcda") {
            let _ = std::fs::remove_file(file);
        }
    }

    /// Why this project's compiler is not one coverage is measured with,
    /// once the configure met it: the words in place of CMake's.
    pub fn refusal(&self) -> Option<String> {
        Compiler::read(&self.call.build)?.refusal()
    }

    /// What the run counted. Blocking.
    pub fn read(&self) -> Result<Measured, String> {
        let build = &self.call.build;
        let compiler = Compiler::read(build)
            .ok_or("The CMake project enables neither C nor C++: nothing was measured")?;
        if let Some(why) = compiler.refusal() {
            return Err(why);
        }
        let reply = Reply::read(build)?;
        let config = reply
            .config(self.call.config.as_deref())
            .ok_or("the build folder's reply has no configuration")?;
        let targets = match self.call.action {
            Action::Ctest => None,
            _ => crate::launcher::target_of(&self.call, &reply)?.map(|t| closure(config, &t)),
        };
        let (mut report, through) = if compiler.is_gcc() {
            (self.read_gcc(&compiler, targets.as_ref())?, "gcov")
        } else {
            (
                self.read_clang(&compiler, config, targets.as_ref())?,
                "llvm-cov",
            )
        };
        self.keep_sources(&mut report);
        Ok(Measured {
            files: file_hits(&report),
            through: through.into(),
        })
    }

    fn read_gcc(
        &self,
        compiler: &Compiler,
        targets: Option<&BTreeSet<String>>,
    ) -> Result<Report, String> {
        let build = &self.call.build;
        if files_under(build, "gcda").is_empty() {
            return Err(NOTHING_RAN.into());
        }
        let notes: Vec<PathBuf> = files_under(build, "gcno")
            .into_iter()
            .filter(|f| targets.is_none_or(|t| of_targets(f, t)))
            .collect();
        let dir = own(build);
        let gcov = find_tool(compiler, "gcov", &dir)?;
        let mut lines = GccLines::default();
        let mut said = String::new();
        // Some at a time: a command line has a length.
        for some in notes.chunks(50) {
            let mut args: Vec<String> = ["--json-format", "--stdout", "--branch-probabilities"]
                .map(String::from)
                .to_vec();
            args.extend(some.iter().map(|f| f.display().to_string()));
            let out = output(&gcov, &args, &dir)?;
            lines.add(&String::from_utf8_lossy(&out.stdout));
            if !out.ok {
                said = out.stderr;
            }
        }
        let report = lines.report();
        if report.files.is_empty() {
            return Err(match said.lines().next() {
                Some(line) => format!("gcov read nothing: {line}"),
                None => "gcov read nothing".into(),
            });
        }
        Ok(report)
    }

    fn read_clang(
        &self,
        compiler: &Compiler,
        config: &Config,
        targets: Option<&BTreeSet<String>>,
    ) -> Result<Report, String> {
        let raw = files_under(&self.profiles(), "profraw");
        if raw.is_empty() {
            return Err(NOTHING_RAN.into());
        }
        let dir = own(&self.call.build);
        let profdata = find_tool(compiler, "llvm-profdata", &dir)?;
        let cov = find_tool(compiler, "llvm-cov", &dir)?;
        // The list in a file: a command line has a length.
        let list = dir.join("profiles.txt");
        let names: Vec<String> = raw.iter().map(|f| f.display().to_string()).collect();
        write(&list, &names.join("\n"))?;
        let merged = dir.join("merged.profdata");
        let args = [
            "merge".to_string(),
            "-sparse".into(),
            format!("--input-files={}", list.display()),
            "-o".into(),
            merged.display().to_string(),
        ];
        let failed = |tool: &str, out: &Output| format!("{tool} failed: {}", out.stderr);
        let out = output(&profdata, &args, &dir)?;
        if !out.ok {
            return Err(failed("llvm-profdata", &out));
        }
        let mut args = vec![
            "export".to_string(),
            "--format=lcov".into(),
            format!("--instr-profile={}", merged.display()),
        ];
        for (ix, program) in self.programs(config, targets).iter().enumerate() {
            if ix > 0 {
                args.push("--object".into());
            }
            args.push(program.display().to_string());
        }
        let out = output(&cov, &args, &dir)?;
        if !out.ok {
            return Err(failed("llvm-cov", &out));
        }
        Ok(parse_lcov(&String::from_utf8_lossy(&out.stdout)))
    }

    /// The built programs and shared libraries of `targets` (all, without),
    /// but for a dependency's `FetchContent` brought.
    fn programs(&self, config: &Config, targets: Option<&BTreeSet<String>>) -> Vec<PathBuf> {
        let deps = self.call.build.join("_deps");
        config
            .targets
            .iter()
            .filter(|t| {
                matches!(
                    t.kind,
                    TargetKind::Executable | TargetKind::SharedLibrary | TargetKind::ModuleLibrary
                )
            })
            .filter(|t| targets.is_none_or(|names| names.contains(&t.name)))
            .filter_map(|t| t.artifacts.first())
            .filter(|f| f.is_file() && !f.starts_with(&deps))
            .cloned()
            .collect()
    }

    /// Keeps the project's own sources, under the name the source folder
    /// has in the call (a compiler may name them through a link's target).
    fn keep_sources(&self, report: &mut Report) {
        let source = &self.call.source;
        let real = source.canonicalize().unwrap_or_else(|_| source.clone());
        let out = [&self.call.build, &self.of];
        for file in &mut report.files {
            if !file.path.starts_with(source) {
                if let Ok(rel) = file.path.strip_prefix(&real) {
                    file.path = source.join(rel);
                }
            }
        }
        report.files.retain(|f| {
            f.path.starts_with(source)
                && !out.iter().any(|dir| f.path.starts_with(dir))
                && f.path.is_file()
        });
    }
}

const NOTHING_RAN: &str = "No instrumented program of the project ran, so nothing was counted";

/// `target` with everything it links or depends on in the project.
fn closure(config: &Config, target: &str) -> BTreeSet<String> {
    let mut names = BTreeSet::new();
    let mut next = vec![target.to_string()];
    while let Some(name) = next.pop() {
        let Some(found) = config.target(&name) else {
            continue;
        };
        if names.insert(name) {
            next.extend(found.links.iter().cloned());
        }
    }
    names
}

/// Whether an object's file belongs to one of `targets`: CMake keeps a
/// target's objects under `CMakeFiles/<target>.dir`.
fn of_targets(file: &Path, targets: &BTreeSet<String>) -> bool {
    file.iter().any(|part| {
        part.to_str()
            .and_then(|p| p.strip_suffix(".dir"))
            .is_some_and(|name| targets.contains(name))
    })
}

/// The files ending in `.extension` under `dir`, sorted; not under a
/// dependency's `_deps`, nor through links.
fn files_under(dir: &Path, extension: &str) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut next = vec![dir.to_path_buf()];
    while let Some(dir) = next.pop() {
        for entry in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            let path = entry.path();
            if kind.is_dir() {
                if entry.file_name() != "_deps" {
                    next.push(path);
                }
            } else if kind.is_file() && path.extension().is_some_and(|e| e == extension) {
                out.push(path);
            }
        }
    }
    out.sort();
    out
}

/// gcov's JSON (`--json-format`: a document a line, one an object file) as
/// a report. A line met more than once (a header in several files, a
/// template's instances) has its counts added; branches an exception alone
/// takes (`throw`) are no branches of the source.
#[derive(Debug, Default)]
struct GccLines {
    files: BTreeMap<PathBuf, BTreeMap<u32, GccLine>>,
}

/// One line: its count, and its branches by how many the line has in an
/// object file, each branch's count added up.
#[derive(Debug, Default)]
struct GccLine {
    hits: u64,
    branches: BTreeMap<usize, Vec<u64>>,
}

impl GccLines {
    fn add(&mut self, text: &str) {
        for document in text.lines() {
            let Ok(json) = serde_json::from_str::<Value>(document) else {
                continue;
            };
            let dir = json
                .get("current_working_directory")
                .and_then(Value::as_str)
                .unwrap_or("");
            for file in list(&json, "files") {
                let Some(name) = file.get("file").and_then(Value::as_str) else {
                    continue;
                };
                let lines = self.files.entry(Path::new(dir).join(name)).or_default();
                for line in list(file, "lines") {
                    let number = line.get("line_number").and_then(Value::as_u64);
                    let Some(number) = number.and_then(|n| u32::try_from(n).ok()) else {
                        continue;
                    };
                    let count = |v: &Value| v.get("count").and_then(Value::as_u64).unwrap_or(0);
                    let taken: Vec<u64> = list(line, "branches")
                        .iter()
                        .filter(|b| b.get("throw").and_then(Value::as_bool) != Some(true))
                        .map(count)
                        .collect();
                    let entry = lines.entry(number).or_default();
                    entry.hits += count(line);
                    if !taken.is_empty() {
                        let sums = entry
                            .branches
                            .entry(taken.len())
                            .or_insert_with(|| vec![0; taken.len()]);
                        for (sum, n) in sums.iter_mut().zip(taken) {
                            *sum += n;
                        }
                    }
                }
            }
        }
    }

    fn report(self) -> Report {
        let files = self
            .files
            .into_iter()
            .filter(|(_, lines)| !lines.is_empty())
            .map(|(path, lines)| {
                let mut file = FileCoverage {
                    path,
                    ..FileCoverage::default()
                };
                for (line, GccLine { hits, branches }) in lines {
                    file.lines.insert(line, hits);
                    for (many, sums) in branches {
                        for (ix, taken) in sums.into_iter().enumerate() {
                            file.branches.push(Branch {
                                line,
                                block: many.to_string(),
                                branch: ix.to_string(),
                                taken: Some(taken),
                            });
                        }
                    }
                }
                file
            })
            .collect();
        Report { files }
    }
}

fn list<'a>(v: &'a Value, key: &str) -> &'a [Value] {
    v.get(key)
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_folder_is_beside_the_users_and_never_taken_for_it() {
        let of = Path::new("/w/out/dev");
        let build = folder(of);
        assert_eq!(build, Path::new("/w/out/dev-weep-coverage"));
        assert!(is_folder(&build) && !is_folder(of));

        let dir = tempfile::tempdir().unwrap();
        let source = dir.path();
        let configured = |name: &str| {
            let build = source.join(name);
            std::fs::create_dir_all(&build).unwrap();
            let text = format!("CMAKE_HOME_DIRECTORY:INTERNAL={}\n", source.display());
            std::fs::write(build.join("CMakeCache.txt"), text).unwrap();
            build
        };
        configured("mine-weep-coverage");
        assert!(crate::folder::configured(source).is_empty());
        let mine = configured("mine");
        configured("mine-weep-coverage");
        assert_eq!(crate::folder::configured(source), [mine]);
    }

    #[test]
    fn the_users_settings_are_carried_over() {
        let cache = "# This is the CMakeCache file.\n//Doc: a\nWITH_X:BOOL=ON\n\
            \"odd:name\":STRING=v\nGTest_DIR:PATH=/usr/lib/cmake/GTest\nZ_DIR:PATH=Z_DIR-NOTFOUND\n\
            EXTRA:UNINITIALIZED=a;b\\c\nEMPTY:STRING=\nCMAKE_CXX_COMPILER:FILEPATH=/usr/bin/clang++\n\
            CMAKE_BUILD_TYPE:STRING=Release\nCMAKE_AR:FILEPATH=/usr/bin/ar\n\
            FETCHCONTENT_BASE_DIR:PATH=/w/build/_deps\ndemo_BINARY_DIR:STATIC=/w/build\n\
            CMAKE_GENERATOR:INTERNAL=Unix Makefiles\n";
        let got = carried(cache, Path::new("/w/build"));
        let names: Vec<&str> = got.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(
            names,
            [
                "WITH_X",
                "odd:name",
                "GTest_DIR",
                "EXTRA",
                "CMAKE_CXX_COMPILER"
            ]
        );
        let script = initial_cache(&got);
        assert!(script.contains("set(WITH_X [===[ON]===] CACHE BOOL \"\" FORCE)"));
        assert!(script.contains("set(EXTRA [===[a;b\\c]===] CACHE STRING \"\" FORCE)"));
        assert_eq!(
            cached(cache, "CMAKE_GENERATOR").as_deref(),
            Some("Unix Makefiles")
        );
    }

    #[test]
    fn a_call_is_covered_in_its_own_folder() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path();
        std::fs::write(
            source.join("CMakePresets.json"),
            r#"{"version": 3, "configurePresets": [{"name": "dev", "binaryDir": "out/dev"}],
               "buildPresets": [{"name": "rel", "configurePreset": "dev", "configuration": "Release"}]}"#,
        )
        .unwrap();
        let mut call = Call::new(Action::Ctest, source.into(), source.join("out/dev"));
        call.preset = Some("dev".into());
        call.build_preset = Some("rel".into());
        let covering = Covering::new(&call);
        let c = &covering.call;
        // Joined a part at a time: `-B` is compared as text, and Windows'
        // `with_file_name` writes its own separator.
        let build = source.join("out").join("dev-weep-coverage");
        assert_eq!((&c.build, c.markers), (&build, true));
        assert_eq!(c.coverage_of, Some(source.join("out/dev")));
        assert_eq!(
            (c.build_preset.as_deref(), c.config.as_deref()),
            (None, Some("Release"))
        );
        assert!(!build.exists(), "nothing is written before the launcher");
        let args = configure_args(c, &source.join("out/dev"), true).join(" ");
        assert!(args.starts_with("--preset dev -S "), "{args}");
        assert!(args.contains(&format!("-B {}", build.display())), "{args}");
        assert!(!args.contains("-G "), "the preset's generator: {args}");

        // Without a preset: the user's generator, else Ninja, and Debug.
        call.preset = None;
        call.build = source.join("mine");
        let covering = Covering::new(&call);
        let args = |ninja| configure_args(&covering.call, &source.join("mine"), ninja).join(" ");
        assert!(args(true).contains("-G Ninja -DCMAKE_BUILD_TYPE="));
        assert!(!args(false).contains("-G "));
        std::fs::create_dir_all(source.join("mine")).unwrap();
        std::fs::write(
            source.join("mine/CMakeCache.txt"),
            "CMAKE_GENERATOR:INTERNAL=Unix Makefiles\n",
        )
        .unwrap();
        assert!(args(true).contains("-G Unix Makefiles"));
        before_configure(&covering.call, &source.join("mine")).unwrap();
        let build = source.join("mine-weep-coverage");
        assert_eq!(
            std::fs::read_to_string(build.join(".gitignore")).unwrap(),
            "*\n"
        );
        // The same settings keep its cache, others do not.
        let cache = build.join("CMakeCache.txt");
        std::fs::write(&cache, "x").unwrap();
        before_configure(&covering.call, &source.join("mine")).unwrap();
        assert!(cache.is_file());
        std::fs::write(source.join("mine/CMakeCache.txt"), "WITH_X:BOOL=ON\n").unwrap();
        before_configure(&covering.call, &source.join("mine")).unwrap();
        assert!(!cache.exists());
        // A folder of that name that is not WEEP's is left alone.
        let other = source.join("other-weep-coverage");
        std::fs::create_dir_all(&other).unwrap();
        std::fs::write(other.join("mine.txt"), "x").unwrap();
        call.build = source.join("other");
        let e = before_configure(&Covering::new(&call).call, &call.build).unwrap_err();
        assert!(e.contains("holds something else"), "{e}");
        assert_eq!(std::fs::read_dir(&other).unwrap().count(), 1);
    }

    #[test]
    fn the_tools_are_named_after_the_compiler() {
        for (name, tool, want) in [
            (
                "x86_64-linux-gnu-g++-13",
                "gcov",
                "x86_64-linux-gnu-gcov-13",
            ),
            ("gcc-ar", "gcov", "gcov"),
            (
                "x86_64-linux-gnu-gcc-ar-13",
                "gcov",
                "x86_64-linux-gnu-gcov-13",
            ),
            ("llvm-ar-18", "llvm-cov", "llvm-cov-18"),
            ("clang++-18", "llvm-profdata", "llvm-profdata-18"),
            ("g++.exe", "gcov", "gcov.exe"),
            ("c++", "gcov", "gcov"),
        ] {
            assert_eq!(beside(name, tool).as_deref(), Some(want), "{name}");
        }
        assert_eq!(beside("ar", "gcov"), None);
        assert_eq!(tool_major("gcov (GCC) 15.3.0\nJSON format"), Some(15));
        assert_eq!(
            tool_major("gcov (Ubuntu 13.2.0-23ubuntu4) 13.2.0\n"),
            Some(13)
        );
        assert_eq!(
            tool_major("LLVM (http://llvm.org/):\n  LLVM version 21.1.8\n"),
            Some(21)
        );
        assert_eq!(tool_major("Apple LLVM version 17.0.0 (clang)"), Some(17));
        assert_eq!(tool_major("hello"), None);
    }

    #[test]
    fn compilers_without_coverage_are_said() {
        let compiler = |id: &str, version: &str, front: &str| Compiler {
            id: id.into(),
            version: version.into(),
            program: "/bin/cc".into(),
            ar: PathBuf::new(),
            front: front.into(),
        };
        for ok in [
            compiler("GNU", "15.3.0", "GNU"),
            compiler("Clang", "21.1.8", "GNU"),
            compiler("AppleClang", "17.0", "GNU"),
        ] {
            assert_eq!(ok.refusal(), None);
        }
        for (no, word) in [
            (compiler("MSVC", "19.4", "MSVC"), "built with MSVC"),
            (compiler("Clang", "21.1.8", "MSVC"), "clang-cl"),
            (compiler("GNU", "8.5.0", "GNU"), "GCC 8.5.0"),
        ] {
            assert!(no.refusal().unwrap().contains(word));
        }
        let gone = compiler("GNU", "999.1", "GNU");
        let e = find_tool(&gone, "gcov", &std::env::temp_dir()).unwrap_err();
        assert!(e.contains("gcov comes with GCC"), "{e}");
        let gone = compiler("Clang", "999.1", "GNU");
        let e = find_tool(&gone, "weep-no-tool", &std::env::temp_dir()).unwrap_err();
        assert!(e.starts_with("weep-no-tool was not found"), "{e}");
    }

    #[test]
    fn gcovs_lines_are_added_up() {
        let mut lines = GccLines::default();
        // One header in two object files, a template's two instances, an
        // exception's branch.
        lines.add(
            r#"{"current_working_directory":"/w","files":[{"file":"a.h","lines":[
{"line_number":3,"count":2,"branches":[{"count":2,"throw":false},{"count":0,"throw":false}]},
{"line_number":4,"count":1,"branches":[{"count":1,"throw":false},{"count":0,"throw":true}]},
{"line_number":9,"count":0,"branches":[]}]}]}"#
                .replace('\n', "")
                .as_str(),
        );
        lines.add("not json\n");
        lines.add(
            r#"{"current_working_directory":"/w","files":[{"file":"/w/a.h","lines":[{"line_number":3,"count":1,"branches":[{"count":0},{"count":1}]},{"line_number":5,"count":1,"branches":[{"count":1},{"count":0}]}]},{"file":"/w/empty.h","lines":[]}]}"#,
        );
        let report = lines.report();
        assert_eq!(report.files.len(), 1);
        let hits = file_hits(&report);
        let got: Vec<(usize, u64, bool)> = hits[0]
            .lines
            .iter()
            .map(|l| (l.line, l.hits, l.partial))
            .collect();
        assert_eq!(
            got,
            [(2, 3, false), (3, 1, false), (4, 1, true), (8, 0, false)]
        );
    }

    #[test]
    fn a_targets_objects_are_its_and_its_libraries() {
        let targets = BTreeSet::from(["unit".to_string(), "math".to_string()]);
        for (file, its) in [
            ("/b/CMakeFiles/unit.dir/t.cpp.gcno", true),
            ("/b/src/CMakeFiles/math.dir/Debug/m.c.gcno", true),
            ("/b/CMakeFiles/other.dir/o.cpp.gcno", false),
        ] {
            assert_eq!(of_targets(Path::new(file), &targets), its, "{file}");
        }
    }
}
