//! The C and C++ pack's test runners (`docs/c-cpp.md`), each a [`Runner`]
//! behind the seam ([`super::runner`]):
//!
//! - [`TEST_BINARY`] (`test-binary`, on `weep.cmake` rows): a GoogleTest or
//!   Catch2 test binary, one runner telling the two apart by the
//!   program's arguments, by what the target links (CMake's file API
//!   reply, `weep_cmake::api`), or by what its source file includes. Also
//!   a `command` row that runs a GoogleTest binary directly (its
//!   arguments carry `--gtest_*` flags).
//! - [`CTEST`] (`ctest`, on `weep.ctest` rows): CTest in the build folder.
//!
//! A `weep.cmake` or `weep.ctest` row resolves to WEEP's own program as
//! CMake's launcher (`weep_cmake::call`): it configures when the folder
//! needs it, builds, then runs the test program. The plans ask it for
//! [`BUILT`] (`--markers`): what comes before that line is the build's
//! output, and a run that never prints it failed to build
//! ([`TestEvent::BuildFinished`]). The test program's own arguments are
//! what the plan rewrites, so the same arguments run the built binary
//! directly (the tests here do that).
//!
//! - GoogleTest ([`gtest`]): its text as the tests run, its JSON report
//!   (into WEEP's cache folder) at the end for the places and messages.
//! - Catch2 ([`catch2`]): its XML reporter on standard output, streamed.
//! - CTest ([`ctest`]): its result lines as the tests run, its JUnit file
//!   at the end for each test's output; `--show-only=json-v1` lists, each
//!   test of GoogleTest's with its place in the source
//!   (`weep_cmake::discovered`).
//! - Why a test failed ([`failures`]): the failed assertion's file and
//!   line, the two sides of an equality.
//! - Coverage ([`cover`]): the rows' tests from an instrumented build
//!   beside the user's, for the Coverage tool.
//! - The gutter ([`Runner::from_source`]): the tests a C++ file's syntax
//!   tree shows (`weep_syntax`'s `cctests`) as `weep.cmake` rows of the
//!   file's project, narrowed by the framework's own filter.

pub mod catch2;
pub mod cover;
pub mod ctest;
pub mod failures;
pub mod gtest;
pub mod xml;

#[cfg(test)]
mod tests;

use super::event::{Stream, Suite, TestEvent};
use super::runner::{
    Dialect, Func, Plan, Prepared, Reader, Runner, SourceFile, SourceTest, TestId, TestPath,
};
use super::tree::TestTree;
use crate::ask::ask;
use crate::config::{Command, RunConfig};
use std::borrow::Cow;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::time::Duration;
use weep_cmake::call::BUILT;
use weep_cmake::{Action, Call, Reply};

pub use weep_cmake::Framework;

/// The run.json types of the two runners' rows (WEEP's own: Fleet has
/// none for CMake), as `weep_cmake::rows` names them.
pub const CMAKE_TYPE: &str = weep_cmake::rows::CMAKE;
pub const CTEST_TYPE: &str = weep_cmake::rows::CTEST;

/// What the machine offers these runners' runs ([`Runner::setup`]): the
/// folder the reports go to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Setup {
    /// `test-reports` in WEEP's cache folder, else the system's temporary
    /// folder.
    pub scratch: PathBuf,
}

/// The folder under WEEP's cache folder that the reports go to.
const REPORTS_DIR: &str = "test-reports";

fn setup(cache: Option<&Path>) -> Setup {
    let scratch = cache
        .map(|c| c.join(REPORTS_DIR))
        .filter(|dir| std::fs::create_dir_all(dir).is_ok())
        .unwrap_or_else(std::env::temp_dir);
    Setup { scratch }
}

fn setup_of(prepared: &Prepared) -> Setup {
    prepared.get::<Setup>().cloned().unwrap_or_else(|| Setup {
        scratch: std::env::temp_dir(),
    })
}

/// A file name no other run has: the process, a count.
fn report_file(scratch: &Path, kind: &str, extension: &str) -> PathBuf {
    use std::sync::atomic::{AtomicUsize, Ordering};
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    scratch.join(format!(
        "weep-{kind}-{}-{}.{extension}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ))
}

/// The framework a source file's includes name: GoogleTest's
/// `gtest/gtest.h` and `gmock/gmock.h`, Catch2's `catch2/...` (v3) or
/// `catch.hpp` (v2, single header).
pub fn framework_of_imports(imports: &[String]) -> Option<Framework> {
    let mut found = None;
    for import in imports {
        let import = import.replace('\\', "/");
        if import.starts_with("gtest/") || import.starts_with("gmock/") {
            return Some(Framework::GoogleTest);
        }
        let name = import.rsplit('/').next().unwrap_or(&import);
        if import.starts_with("catch2/") || name == "catch.hpp" || name == "catch_amalgamated.hpp" {
            found = Some(Framework::Catch2);
        }
    }
    found
}

/// The files a C or C++ text includes (`#include <x>`, `#include "x"`),
/// read from its lines without a parse.
pub fn includes(text: &str) -> Vec<String> {
    text.lines()
        .filter_map(|line| {
            let rest = line.trim_start().strip_prefix('#')?.trim_start();
            let rest = rest.strip_prefix("include")?.trim_start();
            let (open, close) = match rest.chars().next()? {
                '<' => ('<', '>'),
                '"' => ('"', '"'),
                _ => return None,
            };
            let inner = rest.strip_prefix(open)?;
            Some(inner[..inner.find(close)?].to_string())
        })
        .collect()
}

/// The framework a program's arguments name: a `--gtest_` flag, or one of
/// Catch2's own long flags.
pub fn framework_of_args(args: &[String]) -> Option<Framework> {
    if args.iter().any(|a| a.starts_with(gtest::PREFIX)) {
        return Some(Framework::GoogleTest);
    }
    let catch2 = args.iter().any(|a| {
        catch2::FLAGS
            .iter()
            .any(|f| a == f || a.starts_with(&format!("{f}=")))
    });
    catch2.then_some(Framework::Catch2)
}

/// Arguments that make a run of a test binary something the Tests tool
/// does not follow: a listing, the help.
fn not_followed(args: &[String]) -> bool {
    args.iter().any(|a| {
        gtest::NOT_FOLLOWED.contains(&a.as_str()) || catch2::NOT_FOLLOWED.contains(&a.as_str())
    })
}

/// `path` against `base` unless absolute.
fn against(base: &Path, path: &Path) -> PathBuf {
    if path.is_absolute() {
        path.to_path_buf()
    } else {
        base.join(path)
    }
}

/// The framework of the binary a launcher call runs: by its arguments,
/// then by what its target links in the build folder's reply, then by
/// what its source file includes (a folder not configured yet). Reads
/// files only.
pub fn framework_of_call(call: &Call) -> Option<Framework> {
    if let Some(found) = framework_of_args(&call.args) {
        return Some(found);
    }
    let file = call.file.as_ref().map(|f| against(&call.source, f));
    if let Ok(reply) = Reply::read(&call.build) {
        if let Some(config) = reply.config(call.config.as_deref()) {
            let target = match (&call.target, &file) {
                (Some(name), _) => config.target(name),
                (None, Some(file)) => config.executable_of(file),
                _ => None,
            };
            if let Some(target) = target {
                return target.framework();
            }
        }
    }
    let text = std::fs::read_to_string(file?).ok()?;
    framework_of_imports(&includes(&text))
}

/// The executable a launcher call runs, from the build folder's reply.
pub fn executable_of_call(call: &Call) -> Option<PathBuf> {
    let reply = Reply::read(&call.build).ok()?;
    let config = reply.config(call.config.as_deref())?;
    let target = match (&call.target, &call.file) {
        (Some(name), _) => config.target(name)?,
        (None, Some(file)) => config.executable_of(&against(&call.source, file))?,
        _ => return None,
    };
    target.executable().map(Path::to_path_buf)
}

/// What a test binary's command is: the launcher's call (`None`: the
/// binary started directly) and the binary's framework; `None` when the
/// command runs no test binary the Tests tool follows.
pub fn binary_test(command: &Command) -> Option<(Option<Call>, Framework)> {
    if let Some(call) = Call::parse(&command.args) {
        let runs = call.action == Action::Run && (call.target.is_some() || call.file.is_some());
        if !runs || not_followed(&call.args) {
            return None;
        }
        let framework = framework_of_call(&call)?;
        return Some((Some(call), framework));
    }
    let gtest = command.args.iter().any(|a| a.starts_with(gtest::PREFIX));
    (gtest && !not_followed(&command.args)).then_some((None, Framework::GoogleTest))
}

/// The launcher's CTest call of a command; `None` for anything else.
pub fn ctest_call(command: &Command) -> Option<Call> {
    let call = Call::parse(&command.args)?;
    let lists = call.args.iter().any(|a| {
        ctest::NOT_FOLLOWED
            .iter()
            .any(|f| a == f || a.starts_with(&format!("{f}=")))
    });
    (call.action == Action::Ctest && !lists).then_some(call)
}

/// What a run tab shows for a command line.
fn display_of(program: &str, args: &[String]) -> String {
    std::iter::once(program)
        .chain(args.iter().map(String::as_str))
        .collect::<Vec<_>>()
        .join(" ")
}

/// `source` with the test program's own arguments replaced by `args`:
/// the call's (with [`Call::markers`]) through the launcher, the
/// command's own for a binary started directly.
fn with_args(source: &Command, call: Option<&Call>, args: Vec<String>, markers: bool) -> Command {
    let mut command = source.clone();
    match call {
        Some(call) => {
            let mut call = call.clone();
            call.args = args;
            call.markers = markers;
            command.args = call.to_args();
            command.display = call.display();
        }
        None => {
            command.display = display_of(&command.program, &args);
            command.args = args;
        }
    }
    command
}

/// When a reader's run counts as built.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Build {
    /// Through the launcher: at [`BUILT`]; a run without it failed to
    /// build.
    Markers,
    /// A binary started directly: built before it started.
    Done,
    /// A listing: nothing to say.
    Unsaid,
}

/// A framework's reader behind the launcher's build.
struct Built {
    inner: Box<dyn Reader>,
    build: Build,
    /// The build ended (or was said to have).
    built: bool,
}

impl Built {
    fn new(inner: Box<dyn Reader>, build: Build) -> Built {
        Built {
            inner,
            build,
            built: build == Build::Unsaid,
        }
    }
}

impl Reader for Built {
    fn feed(&mut self, stream: Stream, line: &str) -> Vec<TestEvent> {
        match self.build {
            Build::Markers if !self.built => {
                if stream == Stream::Stdout && line == BUILT {
                    self.built = true;
                    return vec![TestEvent::BuildFinished { success: true }];
                }
                vec![TestEvent::Text {
                    stream,
                    line: line.to_string(),
                }]
            }
            Build::Done if !self.built => {
                self.built = true;
                let mut out = vec![TestEvent::BuildFinished { success: true }];
                out.extend(self.inner.feed(stream, line));
                out
            }
            _ => self.inner.feed(stream, line),
        }
    }

    fn finish(&mut self) -> Vec<TestEvent> {
        match self.build {
            Build::Markers if !self.built => vec![TestEvent::BuildFinished { success: false }],
            Build::Done if !self.built => {
                self.built = true;
                let mut out = vec![TestEvent::BuildFinished { success: true }];
                out.extend(self.inner.finish());
                out
            }
            _ => self.inner.finish(),
        }
    }
}

/// A test's name in parts: GoogleTest's `Suite.Name` as the suite's row
/// and the test's (a parameterised test's `/` parts kept as they are:
/// `Nums/P` › `Even/1`); a Catch2 section's inside its case; any other
/// name (a Catch2 case's) as it is.
pub fn binary_path(name: &str) -> TestPath {
    if let Some(section) = catch2::section_path(name) {
        return section;
    }
    match name.split_once('.') {
        Some((suite, test)) if gtest::is_full_name(name) => TestPath {
            groups: vec![suite.to_string()],
            leaf: test.to_string(),
            location: None,
            within: Vec::new(),
        },
        _ => TestPath::plain(name),
    }
}

/// [`TEST_BINARY`]'s dialect.
pub const BINARY_DIALECT: Dialect = Dialect {
    path: Func::Static(&binary_path),
    failure: Func::Static(&failures::failure),
    sides: (
        Cow::Borrowed(failures::SIDES.0),
        Cow::Borrowed(failures::SIDES.1),
    ),
    ..Dialect::PLAIN
};

/// [`CTEST`]'s dialect: names as CTest has them; a test's failure read
/// from its output as either framework prints it.
pub const CTEST_DIALECT: Dialect = Dialect {
    path: Func::Static(&TestPath::plain),
    failure: Func::Static(&failures::failure),
    sides: (
        Cow::Borrowed(failures::SIDES.0),
        Cow::Borrowed(failures::SIDES.1),
    ),
    ..Dialect::PLAIN
};

/// The suite of a test binary's run: the target (or the binary) by name,
/// its places read against the project's folder.
fn binary_suite(source: &Command, call: Option<&Call>) -> Suite {
    let stem = |p: &Path| {
        p.file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default()
    };
    let (name, dir) = match call {
        Some(call) => {
            let name = call
                .target
                .clone()
                .or_else(|| executable_of_call(call).map(|e| stem(&e)))
                .or_else(|| call.file.as_deref().map(stem))
                .unwrap_or_default();
            (name, call.source.clone())
        }
        None => (stem(Path::new(&source.program)), source.cwd.clone()),
    };
    Suite {
        dir: Some(dir),
        ..Suite::named(&name)
    }
}

/// A run of a test binary.
#[derive(Clone, Debug, PartialEq)]
pub struct BinaryPlan {
    pub framework: Framework,
    call: Option<Call>,
    source: Command,
    command: Command,
    setup: Setup,
    /// GoogleTest's JSON report.
    report: Option<PathBuf>,
    suite: Suite,
}

impl BinaryPlan {
    fn new(
        source: &Command,
        framework: Framework,
        call: Option<Call>,
        setup: &Setup,
    ) -> BinaryPlan {
        let user = match &call {
            Some(call) => call.args.clone(),
            None => source.args.clone(),
        };
        let (args, report) = match framework {
            Framework::GoogleTest => {
                let report = report_file(&setup.scratch, "gtest", "json");
                (gtest::run_args(&user, &report), Some(report))
            }
            Framework::Catch2 => (catch2::run_args(&user), None),
        };
        let command = with_args(source, call.as_ref(), args, true);
        BinaryPlan {
            framework,
            suite: binary_suite(source, call.as_ref()),
            call,
            source: source.clone(),
            command,
            setup: setup.clone(),
            report,
        }
    }

    /// The test program's own arguments as the configuration gave them.
    fn user_args(&self) -> &[String] {
        match &self.call {
            Some(call) => &call.args,
            None => &self.source.args,
        }
    }

    /// The same run with the program's arguments `args`.
    fn with_user_args(&self, args: Vec<String>) -> BinaryPlan {
        let source = with_args(&self.source, self.call.as_ref(), args.clone(), false);
        let call = self.call.clone().map(|mut c| {
            c.args = args;
            c
        });
        BinaryPlan::new(&source, self.framework, call, &self.setup)
    }
}

impl Plan for BinaryPlan {
    fn command(&self) -> &Command {
        &self.command
    }

    fn source(&self) -> &Command {
        &self.source
    }

    fn reader(&self) -> Box<dyn Reader> {
        let inner: Box<dyn Reader> = match self.framework {
            Framework::GoogleTest => Box::new(gtest::GtestReader::new(
                self.suite.clone(),
                self.report.clone(),
                false,
            )),
            Framework::Catch2 => Box::new(catch2::Catch2Reader::new(self.suite.clone(), false)),
        };
        let build = if self.call.is_some() {
            Build::Markers
        } else {
            Build::Done
        };
        Box::new(Built::new(inner, build))
    }

    fn dialect(&self) -> Dialect {
        BINARY_DIALECT
    }

    fn reruns_failed(&self) -> bool {
        true
    }

    fn rerun_failed(&self, failed: &[TestId]) -> Option<Box<dyn Plan>> {
        if failed.is_empty() {
            return None;
        }
        let names: Vec<&str> = failed.iter().map(|t| t.name.as_str()).collect();
        let args = match self.framework {
            Framework::GoogleTest => gtest::filtered(self.user_args(), &gtest::filter_of(&names)),
            // A failed section's case runs whole.
            Framework::Catch2 => {
                let mut cases: Vec<&str> = Vec::new();
                for (case, _) in names.iter().map(|n| catch2::case_of(n)) {
                    if !cases.contains(&case) {
                        cases.push(case);
                    }
                }
                catch2::filtered(self.user_args(), &catch2::spec_of(&cases))
            }
        };
        Some(Box::new(self.with_user_args(args)))
    }

    fn fallback(&self, _tree: &TestTree) -> Option<(Box<dyn Plan>, String)> {
        None
    }

    fn list(&self) -> Option<Box<dyn Plan>> {
        let (args, report) = match self.framework {
            Framework::GoogleTest => {
                let report = report_file(&self.setup.scratch, "gtest-list", "json");
                (gtest::list_args(self.user_args(), &report), Some(report))
            }
            Framework::Catch2 => (catch2::list_args(self.user_args()), None),
        };
        // The binary itself where the reply names it: built already.
        let direct = self.call.as_ref().and_then(executable_of_call);
        let (command, markers) = match (&self.call, direct) {
            (Some(_), Some(exe)) => {
                let program = exe.to_string_lossy().into_owned();
                let command = Command {
                    display: display_of(&program, &args),
                    program,
                    args,
                    ..self.source.clone()
                };
                (command, false)
            }
            (call, _) => (
                with_args(&self.source, call.as_ref(), args, call.is_some()),
                call.is_some(),
            ),
        };
        Some(Box::new(ListPlan {
            command,
            source: self.source.clone(),
            kind: match self.framework {
                Framework::GoogleTest => ListKind::Gtest(report),
                Framework::Catch2 => ListKind::Catch2,
            },
            suite: self.suite.clone(),
            markers,
            dialect: BINARY_DIALECT,
        }))
    }

    fn boxed(&self) -> Box<dyn Plan> {
        // A new report file for each run.
        Box::new(BinaryPlan::new(
            &self.source,
            self.framework,
            self.call.clone(),
            &self.setup,
        ))
    }
}

/// What a listing reads.
#[derive(Clone, Debug, PartialEq)]
enum ListKind {
    Gtest(Option<PathBuf>),
    Catch2,
    Ctest,
}

/// A listing of a run's tests, each with its place.
#[derive(Clone, Debug)]
pub struct ListPlan {
    command: Command,
    source: Command,
    kind: ListKind,
    suite: Suite,
    /// Through the launcher.
    markers: bool,
    dialect: Dialect,
}

impl Plan for ListPlan {
    fn command(&self) -> &Command {
        &self.command
    }

    fn source(&self) -> &Command {
        &self.source
    }

    fn reader(&self) -> Box<dyn Reader> {
        let inner: Box<dyn Reader> = match &self.kind {
            ListKind::Gtest(report) => Box::new(gtest::GtestReader::new(
                self.suite.clone(),
                report.clone(),
                true,
            )),
            ListKind::Catch2 => Box::new(catch2::Catch2Reader::new(self.suite.clone(), true)),
            ListKind::Ctest => Box::new(ctest::ListReader::new(self.suite.clone())),
        };
        let build = if self.markers {
            Build::Markers
        } else {
            Build::Unsaid
        };
        Box::new(Built::new(inner, build))
    }

    fn dialect(&self) -> Dialect {
        self.dialect.clone()
    }

    fn reruns_failed(&self) -> bool {
        false
    }

    fn rerun_failed(&self, _failed: &[TestId]) -> Option<Box<dyn Plan>> {
        None
    }

    fn fallback(&self, _tree: &TestTree) -> Option<(Box<dyn Plan>, String)> {
        None
    }

    fn list(&self) -> Option<Box<dyn Plan>> {
        None
    }

    fn boxed(&self) -> Box<dyn Plan> {
        Box::new(self.clone())
    }
}

/// A CTest run.
#[derive(Clone, Debug, PartialEq)]
pub struct CtestPlan {
    call: Call,
    source: Command,
    command: Command,
    setup: Setup,
    /// The JUnit file; `None` for a CTest that takes none (older than
    /// 3.21: [`Plan::fallback`]).
    junit: Option<PathBuf>,
}

impl CtestPlan {
    fn new(source: &Command, call: Call, setup: &Setup, junit: bool) -> CtestPlan {
        let junit = junit.then(|| report_file(&setup.scratch, "ctest", "xml"));
        let args = ctest::run_args(&call.args, junit.as_deref());
        CtestPlan {
            command: with_args(source, Some(&call), args, true),
            call,
            source: source.clone(),
            setup: setup.clone(),
            junit,
        }
    }
}

/// The configuration a listing of `call`'s tests names (`-C`): the row's,
/// else in a multi-configuration folder (Visual Studio's, CMake's default
/// on Windows) the one the launcher's run takes, since there CTest lists
/// no test without one. A single-configuration folder is listed as it is.
fn listing_config(call: &Call) -> Option<String> {
    call.config.clone().or_else(|| {
        Reply::read(&call.build)
            .is_ok_and(|r| r.multi_config)
            .then(|| weep_cmake::launcher::DEFAULT_CONFIG.to_string())
    })
}

/// The `ctest` program of the build folder `build` (its reply's), else
/// the bare name.
fn ctest_program(build: &Path) -> String {
    Reply::read(build)
        .ok()
        .and_then(|r| r.ctest)
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_else(|| "ctest".to_string())
}

impl Plan for CtestPlan {
    fn command(&self) -> &Command {
        &self.command
    }

    fn source(&self) -> &Command {
        &self.source
    }

    fn reader(&self) -> Box<dyn Reader> {
        let inner = ctest::CtestReader::new(ctest::suite(&self.call.source), self.junit.clone());
        Box::new(Built::new(Box::new(inner), Build::Markers))
    }

    fn dialect(&self) -> Dialect {
        CTEST_DIALECT
    }

    fn reruns_failed(&self) -> bool {
        true
    }

    fn rerun_failed(&self, failed: &[TestId]) -> Option<Box<dyn Plan>> {
        if failed.is_empty() {
            return None;
        }
        let names: Vec<&str> = failed.iter().map(|t| t.name.as_str()).collect();
        let mut call = self.call.clone();
        call.args = ctest::filtered(&self.call.args, &names);
        let source = with_args(&self.source, Some(&call), call.args.clone(), false);
        Some(Box::new(CtestPlan::new(
            &source,
            call,
            &self.setup,
            self.junit.is_some(),
        )))
    }

    fn fallback(&self, tree: &TestTree) -> Option<(Box<dyn Plan>, String)> {
        if !tree.unreadable() || self.junit.is_none() {
            return None;
        }
        let plan = CtestPlan::new(&self.source, self.call.clone(), &self.setup, false);
        Some((
            Box::new(plan),
            "This CTest takes no --output-junit (CMake 3.21 and later do); running again \
             without it, so the tests' output is not kept."
                .to_string(),
        ))
    }

    fn list(&self) -> Option<Box<dyn Plan>> {
        // Through the launcher, which matches the tests to their programs'
        // own for their places.
        let args = ctest::list_args(
            &self.call.args,
            &self.call.build,
            listing_config(&self.call).as_deref(),
        );
        let mut call = self.call.clone();
        call.action = Action::CtestList;
        Some(Box::new(ListPlan {
            command: with_args(&self.source, Some(&call), args, false),
            source: self.source.clone(),
            kind: ListKind::Ctest,
            suite: ctest::suite(&self.call.source),
            markers: false,
            dialect: CTEST_DIALECT,
        }))
    }

    fn boxed(&self) -> Box<dyn Plan> {
        Box::new(CtestPlan::new(
            &self.source,
            self.call.clone(),
            &self.setup,
            self.junit.is_some(),
        ))
    }
}

/// A row of `kind` in memory.
fn row(name: String, kind: &str, args: Vec<String>) -> RunConfig {
    RunConfig {
        name,
        kind: kind.to_string(),
        program: None,
        args,
        cargo_args: Vec::new(),
        working_dir: None,
        environment: Default::default(),
        environment_file: None,
        depends_on: Vec::new(),
        allow_parallel_run: false,
        rest: Default::default(),
        line: None,
    }
}

/// A `weep.cmake` row running what `call` runs, with the program's
/// arguments `args`.
pub fn cmake_row(name: String, call: &Call, args: Vec<String>) -> RunConfig {
    let mut config = row(name, CMAKE_TYPE, args);
    let mut put = |key: &str, value: Option<String>| {
        if let Some(value) = value {
            config
                .rest
                .insert(key.into(), serde_json::Value::String(value));
        }
    };
    put("target", call.target.clone());
    put(
        "file",
        call.file.as_ref().map(|f| f.to_string_lossy().into_owned()),
    );
    put("project", Some(call.source.to_string_lossy().into_owned()));
    put("preset", call.preset.clone());
    put("buildPreset", call.build_preset.clone());
    put("config", call.config.clone());
    config
}

/// [`TEST_BINARY`]'s [`Runner::debug_one`]: the row that runs the one
/// test, of the run's own kind (a `weep.cmake` row, or the `command` row
/// of a binary started directly), in the run's folder and environment.
fn binary_debug_one(origin: &Command, test: &TestId) -> Option<RunConfig> {
    let (call, framework) = binary_test(origin)?;
    let user = match &call {
        Some(call) => &call.args,
        None => &origin.args,
    };
    let args = match framework {
        Framework::GoogleTest => gtest::filtered(user, &test.name),
        Framework::Catch2 => catch2::narrowed(user, &test.name),
    };
    let mut config = match &call {
        Some(call) => cmake_row(test.name.clone(), call, args),
        None => RunConfig {
            program: Some(origin.program.clone()),
            ..row(test.name.clone(), "command", args)
        },
    };
    config.working_dir = Some(origin.cwd.to_string_lossy().into_owned());
    config.environment = origin.env.iter().cloned().collect();
    Some(config)
}

/// How long CTest may take to list the one test to debug (an estimate: a
/// listing takes milliseconds, but a project may discover its tests by
/// running their programs, `gtest_discover_tests`' `PRE_TEST`).
const ASK_LIMIT: Duration = Duration::from_secs(20);

/// The question that lists the one test `name` of a CTest call.
fn ctest_question(call: &Call, name: &str, origin: &Command) -> Command {
    let mut args = vec![
        "--show-only=json-v1".to_string(),
        "--test-dir".into(),
        call.build.display().to_string(),
        "-R".into(),
        ctest::regex_of(&[name]),
    ];
    if let Some(config) = listing_config(call) {
        args.extend(["-C".into(), config]);
    }
    let program = ctest_program(&call.build);
    Command {
        display: display_of(&program, &args),
        program,
        args,
        ..origin.clone()
    }
}

/// [`CTEST`]'s [`Runner::debug_ask`]: a `command` row with the test's
/// command, folder and environment as CTest lists them (the build folder
/// built when the run did). Asks `ctest --show-only=json-v1` for that one
/// test, for [`ASK_LIMIT`] at most.
fn ctest_debug_ask(
    origin: &Command,
    test: &TestId,
    given_up: &AtomicBool,
) -> Result<RunConfig, String> {
    ctest_debug_within(origin, test, given_up, ASK_LIMIT)
}

fn ctest_debug_within(
    origin: &Command,
    test: &TestId,
    given_up: &AtomicBool,
    limit: Duration,
) -> Result<RunConfig, String> {
    let call = ctest_call(origin).ok_or("The run is not CTest's")?;
    let question = ctest_question(&call, &test.name, origin);
    let answer = ask(&question, limit, given_up).map_err(|e| e.words("ctest"))?;
    let json: serde_json::Value = serde_json::from_str(&answer.stdout).map_err(|_| {
        let said = answer.stderr.lines().find(|l| !l.trim().is_empty());
        match said {
            Some(line) => format!("ctest did not list '{}': {}", test.name, line.trim()),
            None => format!("ctest did not list '{}'", test.name),
        }
    })?;
    ctest_row(&ctest::listing(&json), &test.name, &call.build, origin).ok_or_else(|| {
        format!(
            "ctest lists no command for '{}': build the project again",
            test.name
        )
    })
}

/// The `command` row of the listed test `name`.
fn ctest_row(
    listed: &[ctest::Listed],
    name: &str,
    build: &Path,
    origin: &Command,
) -> Option<RunConfig> {
    let test = listed.iter().find(|t| t.name == name)?;
    let (program, args) = test.command.split_first()?;
    let mut config = RunConfig {
        program: Some(program.clone()),
        ..row(test.name.clone(), "command", args.to_vec())
    };
    config.working_dir = Some(
        test.working_dir
            .clone()
            .unwrap_or_else(|| build.to_string_lossy().into_owned()),
    );
    config.environment = origin.env.iter().cloned().collect();
    config.environment.extend(test.environment.iter().cloned());
    Some(config)
}

/// [`TEST_BINARY`]'s [`Runner::claims_source`]: a file that includes
/// GoogleTest's or Catch2's header, in a CMake project (the top folder,
/// `weep_cmake::top_source`, that it gives).
fn claims_source(file: &SourceFile) -> Option<PathBuf> {
    framework_of_imports(file.imports)?;
    weep_cmake::top_source(file.root, file.path)
}

/// [`TEST_BINARY`]'s [`Runner::from_source`]: a `weep.cmake` row for each
/// test the tree found, the file's executable narrowed to it by its
/// framework's own filter: GoogleTest's `--gtest_filter` (`Suite.Name`,
/// `*/Suite.Name/*` for a `TEST_P`, every form of the suite for a
/// fixture), Catch2's case name with `-c` for each section.
fn from_source(file: &SourceFile, dir: &Path, tests: &[SourceTest]) -> Vec<Option<RunConfig>> {
    let Some(framework) = framework_of_imports(file.imports) else {
        return tests.iter().map(|_| None).collect();
    };
    let source_row = |name: String, args: Vec<String>| {
        let mut config = row(name, CMAKE_TYPE, args);
        config.rest.insert(
            "file".into(),
            serde_json::Value::String(file.path.to_string_lossy().into_owned()),
        );
        config.rest.insert(
            "project".into(),
            serde_json::Value::String(dir.to_string_lossy().into_owned()),
        );
        config
    };
    tests
        .iter()
        .map(|test| {
            let own = test.titles.last()?;
            match framework {
                Framework::GoogleTest => {
                    let filter = if test.group {
                        gtest::group_filter(&own.text)
                    } else {
                        match &own.pattern {
                            Some(pattern) => gtest::glob(pattern),
                            None => own.text.clone(),
                        }
                    };
                    Some(source_row(
                        own.text.clone(),
                        vec![format!("--gtest_filter={filter}")],
                    ))
                }
                Framework::Catch2 => {
                    let (case, sections) = test.titles.split_first()?;
                    let mut args = vec![match &case.pattern {
                        Some(pattern) => catch2::glob(pattern),
                        None => catch2::spec_name(&case.text),
                    }];
                    for section in sections {
                        args.push("-c".into());
                        args.push(section.text.clone());
                    }
                    let name = test
                        .titles
                        .iter()
                        .map(|t| t.text.as_str())
                        .collect::<Vec<_>>()
                        .join(" > ");
                    Some(source_row(name, args))
                }
            }
        })
        .collect()
}

/// GoogleTest and Catch2 test binaries, on `weep.cmake` rows (and a
/// `command` row that runs a GoogleTest binary directly).
pub const TEST_BINARY: Runner = Runner {
    id: Cow::Borrowed("test-binary"),
    is_test: |command| binary_test(command).is_some(),
    own_rows_only: false,
    variants: &[],
    prepare: |command, _| command.clone(),
    setup: |cache, _, _| Prepared::new(setup(cache)),
    reruns_failed: true,
    plan: Func::Static(&|command: &Command, prepared: &Prepared| {
        let (call, framework) = binary_test(command)?;
        Some(Box::new(BinaryPlan::new(
            command,
            framework,
            call,
            &setup_of(prepared),
        )) as Box<dyn Plan>)
    }),
    debug_one: binary_debug_one,
    debug_ask: None,
    claims_source,
    from_source,
};

/// CTest, on `weep.ctest` rows.
pub const CTEST: Runner = Runner {
    id: Cow::Borrowed("ctest"),
    is_test: |command| ctest_call(command).is_some(),
    own_rows_only: false,
    variants: &[],
    prepare: |command, _| command.clone(),
    setup: |cache, _, _| Prepared::new(setup(cache)),
    reruns_failed: true,
    plan: Func::Static(&|command: &Command, prepared: &Prepared| {
        let call = ctest_call(command)?;
        Some(Box::new(CtestPlan::new(command, call, &setup_of(prepared), true)) as Box<dyn Plan>)
    }),
    // Its command is CTest's to say.
    debug_one: |_, _| None,
    debug_ask: Some(ctest_debug_ask),
    claims_source: |_| None,
    from_source: |_, _, _| Vec::new(),
};
