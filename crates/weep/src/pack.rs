//! What a language's row gives the common tools (`docs/roadmap.md`, M11):
//! the one place where the names in the language table (`weep_lang`:
//! `test_runners`, `build_tool`, `manifests`, `adapter`, `run_types`,
//! `toolchain`) reach the code behind them. A tool asks here with what it
//! has in hand (a run.json row's `"type"`, a command, a file, the
//! workspace's root, the languages present) and gets what to use, or
//! nothing; no tool names a language's runner, build tool or adapter.
//!
//! Each name is looked up in the crate that implements it, as a toolchain
//! kind is in `weep_toolchain`:
//!
//! | The row's field | Found by | Is |
//! | --- | --- | --- |
//! | `test_runners` | `weep_run::testing::runner` | `Runner` of a run.json type: is this command a test run, the `Plan` that starts and reads it |
//! | `build_tool` (and `more_build_tools`) | `weep_cargo::build_tool`, `weep_npm::build_tool`, `weep_run::cmake::build_tool`, `weep_pyproject::build_tool`, `weep_gomod::build_tool`, `weep_dotnet::build_tool`, `weep_gradle::build_tool`, `weep_maven::build_tool`, `weep_jig::build_tool` | `BuildTool`: the packages, a build's messages, coverage |
//! | `build_tool`, `manifests` | `weep_crates::help` | `Help`: help in the manifest |
//! | `build_tool`, `run_types` | `weep_run::cargo::debug_build` | the build before a debug session (cargo's, CMake's) |
//! | `adapter` | `weep_dap::find_adapter` | the adapter's command on this machine |
//! | `toolchain` | `weep_toolchain::kind` | `Kind` |
//! | `checker` | `weep_lsp::checker::checker` | `Checker`: the status bar's item for what a server runs over the project |
//!
//! Rust's are the only implementations (libtest, cargo, lldb-dap), so
//! what each hands back is still in its own shape; a second language adds
//! a row to the table and an entry to the lookup of the crate it is in.
//!
//! Rule 4 of admission is asked here too: [`Present`] is the languages a
//! workspace holds a file of, and [`Present::offers`] whether a tool that
//! stands on a rung of the ladder (`Tests` on a test runner, the build
//! tool's tool on a build tool) is offered there.
//!
//! M12: the three slots every IDE fills per language (the build tool's
//! tool, the toolchain's status item, the checker's) are a row's
//! `build_tool`, `toolchain` and `checker`, each shown only while the
//! language is present; the build tool's tool reads every manifest below
//! the root ([`build_tools_among`]), of every build tool present; and the
//! actions of a tool on a rung leave Goto and the keymap with it
//! ([`Present::hidden_actions`]).

use crate::workspace::Tool;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use weep_cargo::BuildTool;
use weep_dap::AdapterCommand;
use weep_lang::{Language, LANGUAGES};
use weep_run::testing::Runner;
use weep_run::Command;

/// Fleet's run.json type for a program started as it is: no language's.
pub const COMMAND: &str = "command";

/// The test runners of a language, in its row's order: one for each
/// run.json type that has one.
pub fn test_runners(row: &Language) -> impl Iterator<Item = Arc<Runner>> {
    row.test_runners
        .iter()
        .filter_map(|(_, name)| weep_run::testing::runner(name))
}

/// The test runner of the rows of a run.json `"type"`.
pub fn test_runner_of_run_type(kind: &str) -> Option<Arc<Runner>> {
    weep_lang::test_runner_of_run_type(kind).and_then(weep_run::testing::runner)
}

/// The build tool of a language.
pub fn build_tool(row: &Language) -> Option<Arc<BuildTool>> {
    row.build_tool.and_then(build_tool_named)
}

/// Every build tool of a language, each with its manifests' file names:
/// its `build_tool`, then its `more_build_tools` (the Java and Kotlin
/// pack's Gradle, then Maven).
pub fn build_tools(
    row: &Language,
) -> impl Iterator<Item = (Arc<BuildTool>, &'static [&'static str])> + '_ {
    row.build_tools()
        .filter_map(|(name, manifests)| Some((build_tool_named(name)?, manifests)))
}

/// The build tool with this name, in whichever crate implements it
/// (cargo's in `weep-cargo`, where the neutral shape lives; the web
/// pack's in `weep-npm`; C and C++'s CMake in `weep-cmake`, its coverage
/// added in `weep-run`; Python's
/// `pyproject` in `weep-pyproject`; Go's `gomod` in `weep-gomod`; .NET's
/// `dotnet` in `weep-dotnet`; jig's `jig` in `weep-jig`).
pub fn build_tool_named(name: &str) -> Option<Arc<BuildTool>> {
    weep_cargo::build_tool(name)
        .or_else(|| weep_npm::build_tool(name))
        .or_else(|| weep_run::cmake::build_tool(name))
        .or_else(|| weep_pyproject::build_tool(name))
        .or_else(|| weep_gomod::build_tool(name))
        .or_else(|| weep_dotnet::build_tool(name))
        .or_else(|| weep_gradle::build_tool(name))
        .or_else(|| weep_maven::build_tool(name))
        .or_else(|| weep_jig::build_tool(name))
}

/// What reads a run step's findings where its build tool prints them as
/// text, not in a form it can be asked for (`BuildTool::with_messages`).
pub enum TextMessages {
    /// C and C++: CMake's builds, through the launcher's call the step's
    /// command is (its source and build folders place the messages' files).
    Cmake(weep_cmake::messages::Reader),
    /// A build tool's text lines (`BuildTool::text_lines`), the files
    /// against the step's folder.
    Lines(weep_cargo::build::TextLines, PathBuf),
    /// The C# and F# pack's rung 5: MSBuild's lines, in its own form
    /// (`file(line,col): error CODE: message [project]`), each finding
    /// once though the build's summary says it again.
    Msbuild(weep_dotnet::messages::Reader),
    /// The web pack: a project's own checker (`tsc`, `vue-tsc`,
    /// `svelte-check`, `astro check`), each in its own form.
    WebCheck(weep_npm::check::Reader),
}

impl TextMessages {
    /// The findings a line of the step's output ends or makes.
    pub fn feed(&mut self, line: &str) -> Vec<weep_cargo::messages::Diagnostic> {
        match self {
            TextMessages::Cmake(reader) => reader.feed(line),
            TextMessages::Lines(lines, cwd) => lines.read(line, cwd).into_iter().collect(),
            TextMessages::Msbuild(reader) => reader.feed(line).into_iter().collect(),
            TextMessages::WebCheck(reader) => reader.feed(line),
        }
    }

    /// The findings still held at the step's end.
    pub fn finish(&mut self) -> Vec<weep_cargo::messages::Diagnostic> {
        match self {
            TextMessages::Cmake(reader) => reader.finish(),
            TextMessages::Lines(..) | TextMessages::Msbuild(_) => Vec::new(),
            TextMessages::WebCheck(reader) => reader.finish(),
        }
    }

    /// Whether the step colours its lines whatever it writes to (`astro
    /// check` has no option against it): the run tab shows them plain.
    pub fn colours(&self) -> bool {
        matches!(self, TextMessages::WebCheck(_))
    }
}

/// Whether `who` is what a build tool's text messages say reports them
/// before the code itself (`<who>::<code>`): the Problems tool shows the
/// two apart.
pub fn is_message_source(who: &str) -> bool {
    weep_cmake::messages::SOURCES.contains(&who)
        || who == weep_dotnet::messages::SOURCE
        || weep_npm::check::SOURCES.contains(&who)
}

/// The reader of a run step's findings printed as text: a CMake row's
/// build; else the text lines of the build tool of the row's type, or,
/// for a row of no language's type (`command`), of the first build tool
/// of the table whose `reads` takes the step's program and arguments (the
/// Go pack's `go build` and `go vet` rows are `command` rows). A .NET
/// row's step, or a `command` row's that runs `dotnet build` and its kin,
/// is read as MSBuild prints, while the table has the .NET build tool; a
/// `java <file>.java` step's as `javac` prints, while the table has
/// Fleet's `java-source-run`; a web project's checker as that prints.
/// `None` for any other step.
pub fn text_messages(kind: &str, command: &Command) -> Option<TextMessages> {
    let own = build_tool_of_run_type(kind);
    if own.as_ref().is_some_and(|t| t.id == weep_cmake::CMAKE.id) {
        let call = weep_run::cmake::call_of(command)?;
        return Some(TextMessages::Cmake(weep_cmake::messages::Reader::new(
            &call.source,
            &call.build,
        )));
    }
    let untyped = weep_lang::of_run_type(kind).is_none();
    if (weep_run::dotnet::is_row(kind) || untyped)
        && weep_dotnet::messages::reads(&command.program, &command.args)
        && LANGUAGES
            .iter()
            .any(|row| row.build_tool == Some(weep_dotnet::DOTNET.id.as_ref()))
    {
        return Some(TextMessages::Msbuild(weep_dotnet::messages::Reader::new(
            &command.cwd,
        )));
    }
    // The web pack's checks, and a `command` row's that names a checker
    // itself, while the table has the row type.
    if (weep_run::web_check::is_row(kind) || (untyped && weep_npm::check::reads(&command.program)))
        && weep_lang::of_run_type(weep_run::web_check::TYPE).is_some()
    {
        return Some(TextMessages::WebCheck(weep_npm::check::Reader::new(
            &command.cwd,
        )));
    }
    // Every build tool of the type's row (Java's: Gradle's and Maven's).
    let candidates: Vec<Arc<BuildTool>> = match weep_lang::of_run_type(kind) {
        Some(row) => build_tools(row).map(|(tool, _)| tool).collect(),
        None => LANGUAGES
            .iter()
            .flat_map(|row| build_tools(row).map(|(tool, _)| tool))
            .collect(),
    };
    let of_tool = candidates.iter().find_map(|tool| {
        let lines = tool.text_lines?;
        (lines.reads)(&command.program, &command.args)
            .then(|| TextMessages::Lines(lines, command.cwd.clone()))
    });
    // `java <file>.java` (Fleet's `java-source-run`, or a `command` row's
    // while the table has the type): `javac`'s lines, no build tool's.
    let javac = weep_run::jvm::JAVAC_LINES;
    of_tool.or_else(|| {
        ((weep_run::jvm::is_row(kind) || untyped)
            && weep_lang::of_run_type(weep_run::jvm::SOURCE_RUN).is_some()
            && (javac.reads)(&command.program, &command.args))
        .then(|| TextMessages::Lines(javac, command.cwd.clone()))
    })
}

/// C and C++: the languages whose program a build tool builds from their
/// sources, so that a source's `main` gets a run icon: each with that
/// build tool. The C# and F# pack's rung 2: C#'s and F#'s entry points
/// (`weep_syntax`'s `entry_points`) run their project, a script or a
/// file-based program through the .NET SDK (`weep_run::dotnet`). The Go
/// pack's rung 2: Go's `func main` in `package main` runs its package as
/// Fleet's `go` row (`weep_run::go`). The Java and Kotlin pack's rung 2:
/// a `main` runs its class through the build the file is in, else `java`
/// on the file (`weep_run::jvm`).
const SOURCE_PROGRAMS: &[(&str, &str)] = &[
    ("c", "cmake"),
    ("cpp", "cmake"),
    ("csharp", "dotnet"),
    ("fsharp", "dotnet"),
    ("go", "go"),
    ("java", "jvm"),
    ("kotlin", "jvm"),
];

/// Whether a file's `main` may get a run icon ([`program_launch`]).
pub fn runs_programs(path: &Path) -> bool {
    weep_lang::of_path(path).is_some_and(|row| SOURCE_PROGRAMS.iter().any(|(id, _)| *id == row.id))
}

/// What a run icon on the `main` of the file at `path` starts, by the
/// build tool that builds its language's programs: CMake's target that
/// compiles it. Reads files; starts nothing.
pub fn program_launch(path: &Path, root: &Path) -> Option<weep_cargo::build::Launch> {
    let row = weep_lang::of_path(path)?;
    let (_, tool) = SOURCE_PROGRAMS.iter().find(|(id, _)| *id == row.id)?;
    match *tool {
        "cmake" => weep_cmake::places::program(path, root),
        // Rung 4: debugged under netcoredbg, but an F# script (F#
        // Interactive is no program netcoredbg debugs).
        "dotnet" => weep_run::dotnet::launch_of(path, root).map(|row| {
            let debug = row.get("type").and_then(|t| t.as_str()) != Some(weep_run::dotnet::FSI);
            weep_cargo::build::Launch { row, debug }
        }),
        // The Go pack: the package's `go` row, which Delve debugs (rung 4,
        // `go_debug.rs`) where the row's adapter is there to name.
        "go" => weep_run::go::launch_of(path, root).map(|row| weep_cargo::build::Launch {
            debug: debuggable(weep_run::go::RUN),
            row,
        }),
        // The Java and Kotlin pack: the class the file's `main` is in
        // (read off its saved text's tree), run by the Gradle project or
        // Maven module the file is in, else by `java` on the file.
        "jvm" => {
            let text = std::fs::read_to_string(path).ok()?;
            let language = weep_syntax::Language::from_file(path)?;
            let tree = weep_syntax::SyntaxTree::parse(language, &text)?;
            let stem = path.file_stem()?.to_string_lossy();
            let class = tree.main_class(&text, &stem)?;
            weep_run::jvm::launch_of(path, root, &class).map(|row| {
                let kind = row.get("type").and_then(|t| t.as_str()).unwrap_or("");
                weep_cargo::build::Launch {
                    debug: debuggable(kind),
                    row,
                }
            })
        }
        _ => None,
    }
}

/// The places in a source file's text where its run icon stands (char
/// offsets of the bytes the tree gives): its entry points
/// (`SyntaxTree::entry_points`), or its first line for a file that runs
/// whole (an F# script).
pub fn program_entries(
    path: &Path,
    tree: &weep_syntax::SyntaxTree,
    text: &str,
) -> Vec<std::ops::Range<usize>> {
    if weep_run::dotnet::runs_whole(path) {
        return std::iter::once(0..0).collect();
    }
    tree.entry_points(text)
}

/// The lines of a source file's own text that start something, beside
/// its entry points ([`program_entries`]): each a place with the row it
/// runs, for the same icons (`workspace/main_icons.rs`). The Go pack: a
/// `//go:generate` line runs that one directive (`weep_run::go`'s
/// `generate_row`, a `command` row of `go generate -run`); a `_test.go`
/// file's are left to the tests' icons, which hold that file's gutter.
/// Reads the text it is given; starts nothing.
pub fn line_places(path: &Path, root: &Path, text: &str) -> Vec<weep_cargo::build::Place> {
    let tool = weep_lang::of_path(path)
        .and_then(|row| SOURCE_PROGRAMS.iter().find(|(id, _)| *id == row.id))
        .map(|(_, tool)| *tool);
    let tests = path
        .file_name()
        .is_some_and(|n| n.to_string_lossy().ends_with("_test.go"));
    match tool {
        Some("go") if !tests => weep_run::go::generate_lines(text)
            .into_iter()
            .filter_map(|line| {
                let row = weep_run::go::generate_row(path, root, &line)?;
                Some(weep_cargo::build::Place {
                    name: line.word,
                    launch: weep_cargo::build::Launch { row, debug: false },
                })
            })
            .collect(),
        _ => Vec::new(),
    }
}

/// The run icons of a file that is no build tool's manifest but names in
/// its text what it starts: a .NET project's `launchSettings.json`, its
/// `Project` profiles (the C# and F# pack's rung 2), while a language
/// whose rows run them is present (rule 4).
pub fn file_places(path: &Path, present: &Present) -> Option<weep_cargo::build::Places> {
    let launches = present.runs_type(weep_run::dotnet::LAUNCH_SETTINGS);
    (launches && weep_run::dotnet::is_launch_settings(path))
        .then_some(dotnet_launch_places as weep_cargo::build::Places)
        // The HTTP client: a request file's requests.
        .or_else(|| requests_file(path).then_some(request_places as weep_cargo::build::Places))
        // A jigfile's module (`*.jig`), no manifest itself: its recipes.
        .or_else(|| {
            manifest_part(path).then_some(weep_jig::project::places as weep_cargo::build::Places)
        })
        // Docker: a Dockerfile's first `FROM`, a Compose file's services.
        .or_else(|| docker_places(path))
}

/// Whether the file at `path` is no manifest but a part of one that a
/// build tool reads with it, so that its save reads the projects again: a
/// jigfile's module.
pub fn manifest_part(path: &Path) -> bool {
    weep_lang::of_path(path)
        .is_some_and(|row| row.run_types.contains(&weep_run::jig::TYPE) && !row.is_manifest(path))
}

/// What a start of a run configuration asks the user first.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RunAsk {
    /// Its arguments, in the prompt: the line under the field, and what is
    /// said of an empty one.
    Arguments { hint: String, needs: String },
    /// Whether to run it.
    Confirm {
        title: String,
        message: Option<String>,
    },
}

/// What a start of `config` asks first, by its type: a `weep.jig` row's
/// recipe that needs arguments the row does not give, or that jig asks a
/// question before (a run tab is no terminal for jig to ask in). Reads
/// files; starts nothing.
pub fn run_asks(config: &weep_run::RunConfig, root: &Path) -> Option<RunAsk> {
    Some(match weep_run::jig::asks(config, root)? {
        weep_run::jig::Ask::Arguments { usage, needs } => RunAsk::Arguments { hint: usage, needs },
        weep_run::jig::Ask::Confirm { question } => RunAsk::Confirm {
            title: format!("Run \u{2018}{}\u{2019}?", config.name),
            message: question,
        },
    })
}

/// `config` with its question answered yes, for one start.
pub fn run_confirmed(config: &weep_run::RunConfig) -> weep_run::RunConfig {
    weep_run::jig::confirmed(config)
}

/// The run icons' reader of the Dockerfile or Compose file at `path`, by
/// the run types its language's row names (`docs/docker.md`).
fn docker_places(path: &Path) -> Option<weep_cargo::build::Places> {
    let row = weep_lang::of_path(path)?;
    let starts = |kind: &str| row.run_types.contains(&kind);
    if starts(weep_run::docker::BUILD) {
        Some(|path, root, text| {
            launches_of(weep_docker::files::dockerfile_places(path, root, text))
        })
    } else if starts(weep_run::docker::COMPOSE_UP) {
        Some(|path, root, text| launches_of(weep_docker::files::compose_places(path, root, text)))
    } else {
        None
    }
}

/// Whether the file at `path`, one the user has open, is a request file
/// whose requests WEEP runs (the HTTP client, `docs/http.md`): its
/// language's row names the run type `weep.http`. The open file is itself
/// the file of its language rule 4 waits for, wherever it lies: one
/// outside the workspace, one the index leaves out (git-ignored) and one
/// made after the index was read have their icons as one inside has.
/// What is not a file's own (the Settings rows, the action in Goto)
/// waits for the index ([`Present`]).
pub fn requests_file(path: &Path) -> bool {
    let kind = weep_run::http::TYPE;
    weep_lang::of_path(path).is_some_and(|row| row.run_types.contains(&kind))
}

/// What a run tab offers under a step that ended, by the step's type and
/// its output: for a request's run that was answered, the response as a
/// document (`workspace/http.rs` opens it on the click).
pub fn run_offer(kind: &str, output: &dyn Fn() -> String) -> Option<&'static str> {
    (weep_run::http::is_row(kind) && weep_http::show::response_document(&output()).is_some())
        .then_some("Open response")
}

/// A request file's run icons: one on each request's line. Never
/// debugged. Reads the text alone; nothing is sent before a click.
fn request_places(path: &Path, root: &Path, text: &str) -> Vec<weep_cargo::build::Place> {
    launches_of(weep_http::rows::places(path, root, text))
}

/// Places that run, and are never debugged.
fn launches_of(
    places: Vec<(std::ops::Range<usize>, serde_json::Value)>,
) -> Vec<weep_cargo::build::Place> {
    places
        .into_iter()
        .map(|(name, row)| weep_cargo::build::Place {
            name,
            launch: weep_cargo::build::Launch { row, debug: false },
        })
        .collect()
}

/// The HTTP client's settings keys: their rows show only where a request
/// file is ([`Present::lookups_keys`], as the lookups keys' do).
pub const HTTP_KEYS: [&str; 5] = [
    "weep.http.followRedirects",
    "weep.http.timeout",
    "weep.http.filesOutsideWorkspace",
    "weep.http.systemEnvironment",
    "weep.http.caFile",
];

fn dotnet_launch_places(path: &Path, root: &Path, text: &str) -> Vec<weep_cargo::build::Place> {
    weep_run::dotnet::launch_places(path, root, text)
        .into_iter()
        .map(|(name, row)| weep_cargo::build::Place {
            name,
            launch: weep_cargo::build::Launch { row, debug: true },
        })
        .collect()
}

/// The run configurations offered beside run.json's own (`existing`), by
/// the languages present (rule 4): the C# and F# pack's rung 2 offers a
/// `dotnet` row for each executable project among the workspace's files
/// (`entries`, relative to `root`), as Rider makes one, and rung 3 a
/// `dotnet-test-experimental` row for each test project VSTest runs; the
/// Go pack's rung 2 a `go` row for each main package and rung 3 a
/// `go-test` row per module with test files and per test package of a
/// module with several; the Java and Kotlin pack's rung 2 a `gradle` row
/// per Gradle application and a `maven-run` row per pom naming its main
/// class; jig a `weep.jig` row for each recipe `jig --list` lists; each
/// written into run.json only once the user edits it.
pub fn offered_runs(
    root: &Path,
    entries: &[String],
    existing: &[weep_run::RunConfig],
    present: &Present,
) -> Vec<weep_run::RunConfig> {
    let files: Vec<&str> = entries.iter().map(String::as_str).collect();
    let mut out = Vec::new();
    if present.runs_type(weep_run::dotnet::PROJECT) {
        out.extend(weep_run::dotnet::offered_rows(root, &files, existing));
    }
    if present.runs_type(weep_run::dotnet::TEST) {
        let mut taken = existing.to_vec();
        taken.extend(out.iter().cloned());
        out.extend(weep_run::dotnet::offered_test_rows(root, &files, &taken));
    }
    if present.runs_type(weep_run::go::RUN) {
        let mut taken = existing.to_vec();
        taken.extend(out.iter().cloned());
        out.extend(weep_run::go::offered_rows(root, &files, &taken));
    }
    // The Go pack's rung 3: a `go-test` row per module with tests, and
    // one per test package of a module that has several.
    if present.runs_type(weep_run::go_test::TEST) {
        let mut taken = existing.to_vec();
        taken.extend(out.iter().cloned());
        out.extend(weep_run::go_test::offered_test_rows(root, &files, &taken));
    }
    // The Java and Kotlin pack's rung 2: a `gradle` row running `run` per
    // Gradle application, a `maven-run` row per pom naming its main class.
    if present.runs_type(weep_run::jvm::GRADLE) {
        let mut taken = existing.to_vec();
        taken.extend(out.iter().cloned());
        out.extend(weep_run::jvm::offered_rows(root, &files, &taken));
    }
    // The Java and Kotlin pack's rung 3: a test row per Gradle project's
    // and Maven module's test sources (Fleet's `gradle` and `maven` rows).
    if present.runs_type("gradle") || present.runs_type("maven") {
        use weep_run::testing::{gradle, surefire};
        let mut taken = existing.to_vec();
        taken.extend(out.iter().cloned());
        let rows = gradle::offered_test_rows(root, &files, &taken);
        taken.extend(rows.iter().cloned());
        out.extend(rows);
        out.extend(surefire::offered_test_rows(root, &files, &taken));
    }
    // jig: a `weep.jig` row for each recipe `jig --list` lists.
    if present.runs_type(weep_run::jig::TYPE) {
        let mut taken = existing.to_vec();
        taken.extend(out.iter().cloned());
        out.extend(weep_run::jig::offered_rows(root, &files, &taken));
    }
    out
}

/// What a line of a run step's output says of the step's failure, in
/// WEEP's words, by the step's type: a .NET build that wants a restore
/// (`NETSDK1004`) and the line that restores it; a test project of
/// Microsoft.Testing.Platform's, which the Tests tool does not read yet
/// (its run stays in a run tab). `None` for any other.
pub fn run_notice(kind: &str, line: &str, args: &[String]) -> Option<String> {
    weep_run::dotnet::is_row(kind)
        .then(|| {
            weep_run::dotnet::restore_words(line, args)
                .or_else(|| weep_run::dotnet::testing_platform_words(line))
        })
        .flatten()
}

/// What a step says before its output, in WEEP's words, by the step's type
/// (`None`: any type, for a Tests tool's run, a debug session's build or
/// coverage, whose lines the type's own rule composed): the Java and
/// Kotlin pack's wrapper rule, where it started the machine's Gradle or
/// Maven in place of the project's wrapper whose distribution is not
/// downloaded (`weep_run::jvm::wrapper_notice`, decision 39). A row of
/// another type (a `command` row the user typed `gradle` into) says
/// nothing: the rule did not choose its program.
pub fn start_notice(kind: Option<&str>, command: &weep_run::Command) -> Option<String> {
    if kind.is_some_and(|k| !weep_run::jvm::is_row(k)) {
        return None;
    }
    weep_run::jvm::wrapper_notice(&command.program, &command.args, &command.cwd)
}

/// C and C++: whether a run of this `"type"` can leave its build tool's
/// projects reading otherwise, so that they are read again when it ends:
/// a CMake row's configure writes the reply the targets are read from.
pub fn reads_projects_after(kind: &str) -> bool {
    build_tool_of_run_type(kind).is_some_and(|t| t.id == weep_cmake::CMAKE.id)
}

/// [`reads_projects_after`] for a run known by its command (the Tests
/// tool's).
pub fn reads_projects_after_command(command: &weep_run::Command) -> bool {
    weep_run::cmake::call_of(command).is_some()
}

/// The Java and Kotlin pack: what Fleet's own keys say into a server's
/// settings, beside its row's (`config`, at its start and at each
/// change). Fleet's `gradle.autoImportOnSave` ("Automatically import
/// project model when build script is saved", on by default) switched
/// off makes JDT LS' `java.configuration.updateBuildConfiguration`
/// `disabled` (the row's default is `automatic`), unless the user's own
/// `weep.jdtls.configuration.updateBuildConfiguration` says which.
pub fn server_settings(
    server: &weep_lang::Server,
    settings: &serde_json::Map<String, serde_json::Value>,
    config: &mut serde_json::Value,
) {
    // Any pack's: a tool of the server's whose arguments the user writes
    // under a key of Fleet's (`go.imports.params`), those of them that are
    // the server's settings (`-local` gopls' `local`), unless the server's
    // own key already says it.
    for row in weep_lang::formatters::FORMATTERS {
        let (Some(key), weep_lang::formatters::Runs::Server { server: of, .. }) =
            (row.params_key, &row.runs)
        else {
            continue;
        };
        if *of != server.id {
            continue;
        }
        let words: Vec<&str> = match settings.get(key) {
            Some(serde_json::Value::String(s)) => s.split_whitespace().collect(),
            Some(serde_json::Value::Array(a)) => a.iter().filter_map(|v| v.as_str()).collect(),
            _ => Vec::new(),
        };
        if let Some(config) = config.as_object_mut() {
            for (setting, value) in row.server_params(&words) {
                config.entry(setting).or_insert(value.into());
            }
        }
    }
    const OWN: &str = "weep.jdtls.configuration.updateBuildConfiguration";
    if server.id != "jdtls"
        || settings.get("gradle.autoImportOnSave") != Some(&serde_json::Value::Bool(false))
        || settings.contains_key(OWN)
    {
        return;
    }
    if let Some(java) = config.as_object_mut() {
        let configuration = java
            .entry("configuration")
            .or_insert_with(|| serde_json::json!({}));
        if let Some(c) = configuration.as_object_mut() {
            c.insert("updateBuildConfiguration".into(), "disabled".into());
        }
    }
}

/// The Java and Kotlin pack: what a server is told when a build tool's
/// "Reload project" or "Download dependencies" ended, so that it imports
/// the project again with what the run left (still offline: the guard
/// stays in the server): JDT LS' `java/projectConfigurationUpdate` for
/// the build file in its root. `None` for a server with no such word, or
/// a root with no build file.
pub fn reimport_notification(
    server: &weep_lang::Server,
    root: &Path,
) -> Option<(&'static str, serde_json::Value)> {
    if server.id != "jdtls" {
        return None;
    }
    let file = [
        "settings.gradle",
        "settings.gradle.kts",
        "build.gradle",
        "build.gradle.kts",
        "pom.xml",
    ]
    .iter()
    .map(|name| root.join(name))
    .find(|p| p.is_file())?;
    let uri = weep_lsp::uri(&file)?;
    Some((
        "java/projectConfigurationUpdate",
        serde_json::json!({ "uri": uri }),
    ))
}

/// The Java and Kotlin pack: whether a server is told of `path`, changed
/// by another program (git, say), only once the user clicks Reload
/// Projects: JDT LS imports a Gradle build again when one of its files
/// changes, and an import runs the build's scripts. A save in WEEP is the
/// user's own doing and follows `gradle.autoImportOnSave`; a `pom.xml` is
/// read, and runs nothing.
pub fn waits_for_reload(server: &weep_lang::Server, path: &Path) -> bool {
    server.id == "jdtls"
        && path.file_name().and_then(|n| n.to_str()).is_some_and(|n| {
            n.ends_with(".gradle") || n.ends_with(".gradle.kts") || n == "gradle.properties"
        })
}

/// C and C++: the arguments a server is started with beside the user's
/// own (`lsp.clangd.arguments`): clangd is told of a CMake build folder's
/// `compile_commands.json` it would not find by itself (a preset's
/// folder; `weep_cmake::folder::compile_commands_dir`), unless the user
/// names a folder or a compilation database (Fleet's
/// `lsp.clangd.compilation.databases`, `smart/databases.rs`, asked first).
/// Reads files; starts nothing.
pub fn server_arguments(server: &weep_lang::Server, root: &Path, args: &mut Vec<String>) {
    if server.id != "clangd" || names_compile_commands(args) {
        return;
    }
    if let Some(dir) = weep_cmake::folder::compile_commands_dir(root) {
        args.push(compile_commands_argument(&dir));
    }
}

/// clangd's argument that names the folder of a `compile_commands.json`.
const COMPILE_COMMANDS: &str = "--compile-commands-dir";

/// Whether clangd's arguments name such a folder already.
pub fn names_compile_commands(args: &[String]) -> bool {
    args.iter().any(|a| a.starts_with(COMPILE_COMMANDS))
}

/// The argument naming `folder`.
pub fn compile_commands_argument(folder: &Path) -> String {
    format!("{COMPILE_COMMANDS}={}", folder.display())
}

/// The manifest help of the build tool with this name, in whichever
/// crate implements it.
fn manifest_help_named(name: &str) -> Option<Arc<weep_crates::Help>> {
    weep_crates::help(name)
        .or_else(|| weep_npm::manifest_help(name))
        .or_else(|| weep_pyproject::manifest_help(name))
        .or_else(|| weep_gomod::manifest_help(name))
        .or_else(|| weep_dotnet::manifest_help(name))
        .or_else(|| weep_gradle::manifest_help(name))
        .or_else(|| weep_maven::manifest_help(name))
}

/// Whether `key` is a manifest help's switch for its registry lookups
/// (`weep.cargo.registryLookups`, `weep.npm.registryLookups`,
/// `weep.pypi.registryLookups`, `weep.go.registryLookups`,
/// `weep.nuget.registryLookups`, `weep.maven.registryLookups` for Gradle's
/// and Maven's files): its
/// settings row shows only where the build tool is present
/// ([`Present::lookups_keys`], rule 4 of admission).
pub fn is_lookups_key(key: &str) -> bool {
    weep_lang::LANGUAGES
        .iter()
        .flat_map(|row| {
            row.build_tools()
                .filter_map(|(name, _)| manifest_help_named(name))
        })
        .chain(
            NATIVE_HELPS
                .iter()
                .filter_map(|name| manifest_help_named(name)),
        )
        .any(|help| help.lookups_key == key)
        || HTTP_KEYS.contains(&key)
}

/// The build tools WEEP has a native manifest help for: their lookups
/// rows are hidden until the tool is present even while no row of the
/// table names it (a pack disabled, a row not yet merged).
const NATIVE_HELPS: [&str; 7] = [
    "cargo",
    "npm",
    "pyproject",
    "gomod",
    "dotnet",
    "gradle",
    "maven",
];

/// The C# and F# pack's rung 5: the workspace setting that names the
/// solution a server told its projects (`weep_lsp::projects`) opens: the
/// .NET build tool's choice.
/// The join of the C# and F# pack's rungs 5 and 6: the solution or
/// project whose packages a build tool's launched row asks to have
/// checked (the .NET tool's "Check Packages"), which starts no run.
pub fn packages_check(row: &serde_json::Value) -> Option<PathBuf> {
    weep_dotnet::project::packages_check(row)
}

pub fn solution_key() -> &'static str {
    weep_dotnet::project::SOLUTION_KEY
}

/// The build tool that reads the file at `path` as its manifest.
pub fn build_tool_of_manifest(path: &Path) -> Option<Arc<BuildTool>> {
    weep_lang::of_manifest(path)
        .and_then(|row| row.build_tool_of_manifest(path))
        .and_then(build_tool_named)
}

/// The checker of a language: what the status bar's item shows.
pub fn checker(row: &Language) -> Option<&'static weep_lsp::checker::Checker> {
    row.checker.and_then(weep_lsp::checker::checker)
}

/// The first of `rows`' runners that says `command` runs its tests.
fn runner_claiming(
    rows: impl IntoIterator<Item = &'static Language>,
    command: &Command,
) -> Option<Arc<Runner>> {
    rows.into_iter()
        .flat_map(test_runners)
        .find(|r| !r.own_rows_only && (r.is_test)(command))
}

/// The runner whose tests `command` runs, whichever language's it is.
pub fn test_runner_of(command: &Command) -> Option<Arc<Runner>> {
    runner_claiming(LANGUAGES, command)
}

/// The runner the Tests tool follows a configuration with: `kind` is the
/// row's `"type"`, `command` what it resolves to. A type that is a
/// language's is asked of that type's runner alone (a language may have a
/// runner for each of several types); one that is no language's
/// (`command`) of each runner in the table's order. `None`: the
/// configuration runs in a run tab.
pub fn test_runner_for(kind: &str, command: &Command) -> Option<Arc<Runner>> {
    match weep_lang::of_run_type(kind) {
        Some(_) => test_runner_of_run_type(kind).filter(|r| (r.is_test)(command)),
        None => test_runner_of(command),
    }
}

/// The values `weep.tests.runner` takes, with the words a list shows for
/// each: every runner's own, in the table's order. The Settings page's
/// list is checked against it (`workspace/tests.rs`).
#[cfg(test)]
pub fn test_runner_variants() -> Vec<(&'static str, &'static str)> {
    let mut out: Vec<(&'static str, &'static str)> = Vec::new();
    for runner in LANGUAGES.iter().flat_map(test_runners) {
        for variant in runner.variants.iter() {
            if !out.contains(variant) {
                out.push(*variant);
            }
        }
    }
    out
}

/// The build tool whose rows a run.json `"type"` is.
pub fn build_tool_of_run_type(kind: &str) -> Option<Arc<BuildTool>> {
    weep_lang::of_run_type(kind).and_then(build_tool)
}

/// A build tool with the manifests it reads among a workspace's files.
#[derive(Clone, Debug)]
pub struct Manifests<T> {
    pub tool: T,
    /// Relative to the workspace's root, in the order they are read
    /// (`weep_cargo::build::discover`).
    pub paths: Vec<PathBuf>,
}

/// The manifests among `files` (relative paths) of each of `tools`, a
/// tool being what it is found by and the file names of its manifests.
/// Tools named twice (two languages with one build tool) are read once,
/// with the manifests of both; a tool with no manifest there is left out.
pub fn manifests_among<'a, T: Clone + PartialEq>(
    files: &[&'a str],
    tools: impl IntoIterator<Item = (T, &'a [&'a str])>,
) -> Vec<Manifests<T>> {
    let mut named: Vec<(T, Vec<&str>)> = Vec::new();
    for (tool, names) in tools {
        match named.iter_mut().find(|(t, _)| *t == tool) {
            Some((_, all)) => all.extend(names.iter().copied()),
            None => named.push((tool, names.to_vec())),
        }
    }
    named
        .into_iter()
        .map(|(tool, names)| Manifests {
            tool,
            paths: weep_cargo::build::discover(files.iter().copied(), &names),
        })
        .filter(|m| !m.paths.is_empty())
        .collect()
}

/// The build tools with a manifest among a workspace's files, at its root
/// or below it, in the table's order. A row whose manifest alone does not
/// make its language present (`manifest_alone`: Python's
/// `pyproject.toml`) has its manifests read only where a file of the
/// language is among `files` (rule 4 of admission).
pub fn build_tools_among(files: &[&str]) -> Vec<Manifests<Arc<BuildTool>>> {
    let waits = LANGUAGES
        .iter()
        .any(|row| row.build_tools().next().is_some() && !row.manifest_alone);
    // One more pass over the files, only where a row waits.
    let present = if waits {
        weep_lang::present(files.iter().copied())
    } else {
        Vec::new()
    };
    let tools = LANGUAGES
        .iter()
        .filter(|row| row.manifest_alone || present.iter().any(|p| p.id == row.id))
        .flat_map(|row| build_tools(row).map(|(tool, manifests)| (ById(tool), manifests)));
    manifests_among(files, tools)
        .into_iter()
        .map(|m| Manifests {
            paths: own_manifests(&m.tool.0.id, m.paths),
            tool: m.tool.0,
        })
        .filter(|m| !m.paths.is_empty())
        .collect()
}

/// `paths` without what a build left: Gradle unpacks jars under `build/`
/// and Maven copies POMs under `target/`, each with a `pom.xml` of some
/// library that is no project of the workspace's
/// (`weep_run::jvm::in_build_output`, the offered rows' rule). The other
/// tools' manifests are taken wherever the index has them.
fn own_manifests(tool: &str, mut paths: Vec<PathBuf>) -> Vec<PathBuf> {
    if matches!(tool, "gradle" | "maven") {
        paths.retain(|p| !weep_run::jvm::in_build_output(p));
    }
    paths
}

/// What the build tool's tool is called and shown with where `tools` are
/// the build tools present: the one's own name and icon ("npm"), several
/// by all their names ("Cargo and npm") under the first's icon. `None`
/// where there is none: the tool keeps the name it has always had.
pub fn build_tool_title(tools: &[Arc<BuildTool>]) -> Option<(String, &'static str)> {
    let names: Vec<&str> = tools.iter().map(|t| &*t.words.name).collect();
    let name = match names.split_last()? {
        (one, []) => one.to_string(),
        (last, rest) => format!("{} and {last}", rest.join(", ")),
    };
    Some((name, crate::cargo_tool::fixed(&tools.first()?.words.icon)))
}

/// The build tools the build tool's tool is named for: of those of the
/// languages present (`present`, in the table's order), the ones with a
/// project found in the workspace (`found`: the ids of the build tools
/// whose manifests were read, [`build_tools_among`]). A language's file
/// alone names no build tool it has no project of: a Gradle project is
/// "Gradle", not "Gradle and Maven", and a build's own `.js` files bring
/// no "npm". Where no project is found at all the tool keeps the names of
/// every build tool present, as it must be called something (a lone
/// source file's "Cargo", "npm").
pub fn titled_build_tools(present: &[Arc<BuildTool>], found: &[&str]) -> Vec<Arc<BuildTool>> {
    let with: Vec<Arc<BuildTool>> = present
        .iter()
        .filter(|tool| found.contains(&&*tool.id))
        .cloned()
        .collect();
    if with.is_empty() {
        present.to_vec()
    } else {
        with
    }
}

/// The titles of the build tool's tool's actions under that name, by
/// their ids (Goto's Actions).
pub fn build_tool_action_titles(name: &str) -> Vec<(&'static str, String)> {
    vec![
        ("weep/build/jump-to-tool", format!("Jump to {name} Tool")),
        ("weep/build/refresh", format!("Refresh {name} Projects")),
    ]
}

/// A build tool compared by its name.
#[derive(Clone)]
struct ById(Arc<BuildTool>);

impl PartialEq for ById {
    fn eq(&self, other: &Self) -> bool {
        self.0.id == other.0.id
    }
}

/// The names of the files in a workspace's root folder itself, which are
/// known before the index is built (and whatever it leaves out).
pub fn root_files(root: &Path) -> Vec<String> {
    std::fs::read_dir(root)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| !t.is_dir()))
        .filter_map(|e| e.file_name().into_string().ok())
        .collect()
}

/// The manifest help for the file at `path`: of the build tool whose
/// manifest it is.
pub fn manifest_help(path: &Path) -> Option<Arc<weep_crates::Help>> {
    weep_lang::of_manifest(path)
        .and_then(|row| row.build_tool_of_manifest(path))
        .or_else(|| {
            LANGUAGES
                .iter()
                .find(|row| is_beside(row, path))?
                .build_tool
        })
        .and_then(manifest_help_named)
}

/// Whether the file at `path` is one the build tool's help reads beside
/// its manifests ([`weep_lang::Language::manifests_beside`]).
fn is_beside(row: &weep_lang::Language, path: &Path) -> bool {
    path.file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| row.manifests_beside.contains(&n))
}

/// The name of the adapter that debugs a configuration of this `"type"`:
/// its language's, and for a `command` row the one for a program of no
/// known language. `None`: WEEP cannot debug the type.
pub fn adapter_name(kind: &str) -> Option<&'static str> {
    match weep_lang::of_run_type(kind) {
        // A check of the project (`weep.web-check`) runs the checker,
        // nothing of the project's.
        Some(_) if weep_run::web_check::is_row(kind) => None,
        Some(row) => row.adapter,
        None => (kind == COMMAND).then_some(weep_dap::NATIVE_ADAPTER),
    }
}

/// The adapter for a configuration of this `"type"` on this machine, or
/// what to say: that the type is not debugged, or that its adapter is
/// missing and what brings it. The refusal of a type names the types
/// that are debugged among the languages `present` alone (rule 4 of
/// admission).
pub fn adapter(
    kind: &str,
    name: &str,
    present: &Present,
    root: &Path,
) -> Result<AdapterCommand, Refusal> {
    let Some(adapter) = adapter_name(kind) else {
        // A language's own type whose debugger is not there yet (the C#
        // and F# pack before rung 4).
        if let Some(row) = weep_lang::of_run_type(kind) {
            return Err(Refusal::Type(format!(
                "WEEP has no debugger for {} yet: '{kind}' configurations ('{name}') run, and are not debugged",
                row.name
            )));
        }
        return Err(Refusal::Type(format!(
            "WEEP debugs {} configurations, not '{kind}' ('{name}')",
            present.debug_types()
        )));
    };
    // The Python pack: an adapter run by the workspace's interpreter
    // (debugpy) is looked for, and missed, under the root's choice.
    weep_dap::find_adapter_at(adapter, adapters_dir().as_deref(), root)
        .ok_or_else(|| Refusal::Adapter(weep_dap::missing_adapter_at(adapter, root)))
}

/// Whether a `command` row's program is launched, or a running process
/// attached to, with the formatters its adapter has for a language's
/// programs ([`weep_dap::has_formatters`]): neither names a language, so a language present whose own adapter is
/// the row's and whose toolchain has formatters for it stands in (a Rust
/// file in the workspace: Rust's for LLDB), and a workspace without one
/// gets none (rule 4 of admission; they can match another language's
/// types). A language's own row needs no asking: its build is its
/// language's.
pub fn command_formatters(present: &Present) -> bool {
    let Some(adapter) = adapter_name(COMMAND) else {
        return false;
    };
    present.0.iter().any(|row| {
        row.adapter == Some(adapter)
            && row
                .toolchain
                .is_some_and(|toolchain| weep_dap::has_formatters(adapter, toolchain))
    })
}

/// WEEP's own folder for debug adapters (rule 4 of admission: where an
/// adapter installed on the user's click goes): `adapters` in WEEP's
/// config folder.
pub fn adapters_dir() -> Option<PathBuf> {
    Some(weep_settings::weep_config_dir()?.join("adapters"))
}

/// The release WEEP can install, on the user's click, for the adapter of
/// a configuration of this `"type"` when that adapter is not on this
/// machine. `None`: the adapter is there, or comes no such way.
pub fn adapter_to_install(kind: &str) -> Option<&'static weep_dap::install::Release> {
    let name = adapter_name(kind)?;
    let own = adapters_dir()?;
    if weep_dap::find_adapter_in(name, Some(&own)).is_some() {
        return None;
    }
    // Installed, and still not found: what it runs on is missing, which
    // the adapter's own words say.
    weep_dap::install::release(name).filter(|r| r.installed(&own).is_none())
}

/// The adapter of a configuration of this `"type"` whose `start` needs
/// no adapter process here (debugpy's attach by `connect`, which speaks
/// to the debuggee's own adapter).
pub fn link_only_adapter(kind: &str, start: &weep_dap::Start) -> Option<AdapterCommand> {
    weep_dap::link_only_adapter(adapter_name(kind)?, start)
}

/// The package manager's line that installs the adapter of a
/// configuration of this `"type"` into WEEP's own folder, on the user's
/// click, where it is missing and comes so (debugpy). `None`: it is here,
/// or comes otherwise ([`adapter_to_install`]), or nothing could install
/// it.
pub fn adapter_package_install(
    kind: &str,
    root: &Path,
) -> Option<weep_dap::install::PackageInstall> {
    let name = adapter_name(kind)?;
    let own = adapters_dir()?;
    if weep_dap::find_adapter_at(name, Some(&own), root).is_some() {
        return None;
    }
    weep_dap::install::package_install(name, root, &own)
}

/// The Go pack: whether a configuration of this `"type"` is debugged by
/// Delve, which is not on this machine and which `go install` (the Go SDK
/// chosen for the workspace at `root`, else `go` on `PATH`) can put into
/// WEEP's own folder on the user's click.
pub fn delve_to_install(kind: &str, root: &Path) -> bool {
    adapter_name(kind) == Some(weep_dap::DLV)
        && adapters_dir().is_some_and(|own| {
            weep_dap::find_adapter_in(weep_dap::DLV, Some(&own)).is_none()
                && weep_dap::go::install_command(&own, root).is_some()
        })
}

/// What makes a debug session's start out of a run.json row, for the
/// types whose adapter takes a configuration of its own rather than a
/// program to launch: the adapter's module, found by the adapter's name.
/// `None`: the row's command is launched (or built first, [`debug_build`]).
pub fn debug_start(kind: &str) -> Option<DebugStart> {
    use crate::debugger::DebugPlan;
    match weep_lang::of_run_type(kind)?.adapter? {
        weep_dap::JS_DEBUG => Some(|c, cx| crate::js_debug::start(c, cx).map(DebugPlan::Start)),
        // The Python pack: Fleet's `python` and `python-tests` rows.
        weep_dap::DEBUGPY => Some(|c, cx| crate::py_debug::start(c, cx).map(DebugPlan::Start)),
        // The C# and F# pack: a project built first, a test's host
        // attached to (`dotnet_debug.rs`).
        weep_dap::NETCOREDBG => Some(crate::dotnet_debug::start),
        // The Go pack: Fleet's `go` and `go-test` rows, WEEP's
        // `weep.go-attach`.
        weep_dap::DLV => Some(|c, cx| crate::go_debug::start(c, cx).map(DebugPlan::Start)),
        // The Java and Kotlin pack: java-debug inside JDT LS.
        weep_dap::JAVA_DEBUG => Some(crate::workspace::debug_jvm::start),
        _ => None,
    }
}

/// [`debug_start`]'s function.
pub type DebugStart = fn(
    &weep_run::RunConfig,
    &crate::js_debug::Context,
) -> Result<crate::debugger::DebugPlan, String>;

/// The adapter that attaches to a running process, whose language nobody
/// knows.
pub fn attach_adapter() -> Result<AdapterCommand, Refusal> {
    let name = weep_dap::NATIVE_ADAPTER;
    weep_dap::find_adapter(name).ok_or_else(|| Refusal::Adapter(weep_dap::missing_adapter(name)))
}

/// Web pack: the session that attaches to the running process `pid`
/// (program `process`) when it is a program of a language present whose
/// adapter attaches to its own (a Node process under js-debug): the
/// adapter's command and the start. `None`: the native adapter's
/// ([`attach_adapter`]), as for any process, or the language's adapter is
/// not on this machine.
pub fn attach_start(
    present: &Present,
    process: &str,
    pid: u32,
    root: &Path,
) -> Option<(AdapterCommand, weep_dap::Start)> {
    let mut names: Vec<&'static str> = present.0.iter().filter_map(|row| row.adapter).collect();
    names.dedup();
    names.into_iter().find_map(|name| {
        let start = weep_dap::attach_to(name, process, pid, root)?;
        let adapter = weep_dap::find_adapter_at(name, adapters_dir().as_deref(), root)?;
        Some((adapter, start))
    })
}

/// The attach dialog's header for the process `pid` (program `process`):
/// the title of the adapter [`attach_start`] would choose by the
/// languages present (`weep_dap::attach_to`, which only reads), else the
/// native adapter's. No adapter is looked for on the disk here.
pub fn attach_title(present: &Present, process: &str, pid: u32, root: &Path) -> &'static str {
    let mut names: Vec<&'static str> = present.0.iter().filter_map(|row| row.adapter).collect();
    names.dedup();
    let name = names
        .into_iter()
        .find(|name| weep_dap::attach_to(name, process, pid, root).is_some())
        .unwrap_or(weep_dap::NATIVE_ADAPTER);
    weep_dap::adapter_title(name)
}

/// Why a configuration is not debugged.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// No adapter is known for its type.
    Type(String),
    /// The adapter is not on this machine.
    Adapter(String),
}

impl Refusal {
    /// The notification's title and text.
    pub fn words(self) -> (&'static str, String) {
        match self {
            Refusal::Type(text) => ("Cannot debug", text),
            Refusal::Adapter(text) => ("No debug adapter found", text),
        }
    }
}

/// Whether WEEP debugs a configuration type at all.
pub fn debuggable(kind: &str) -> bool {
    adapter_name(kind).is_some()
}

/// Whether a type is a language's own with an adapter (a `cargo` row),
/// not a plain program's.
pub fn debugs_its_language(kind: &str) -> bool {
    weep_lang::of_run_type(kind).is_some_and(|row| row.adapter.is_some())
}

/// The build a debug session of a configuration of this `"type"` starts
/// with: its build tool's, where the tool builds what is then launched.
/// `None`: the row's program is launched as it is.
pub fn debug_build(kind: &str) -> Option<weep_run::cargo::BuildOf> {
    weep_lang::of_run_type(kind)?
        .build_tool
        .and_then(weep_run::cargo::debug_build)
}

/// A file name of the language a run.json `"type"` is of, for the icon a
/// configuration of the type shows: its language's file icon.
pub fn file_of_run_type(kind: &str) -> Option<String> {
    let row = weep_lang::of_run_type(kind)?;
    match row.extensions.first() {
        Some(ext) => Some(format!("a.{ext}")),
        // A language known by file names alone (a Compose file).
        None => row
            .file_names
            .iter()
            .find(|name| !name.contains('*'))
            .map(|name| name.to_string()),
    }
}

/// [`file_of_run_type`] for one started step, whose command may say more
/// than its type: a JVM row that runs a Kotlin file's `main` (the init
/// script's task of a file class, `<File>Kt.main`, or Maven's
/// `-Dexec.mainClass=…Kt`, `weep_run::jvm`) shows Kotlin's icon, the
/// type's row being Java's. By the class's name: a file class renamed
/// with `@JvmName` keeps Java's.
pub fn file_of_step(kind: &str, command: &Command) -> Option<String> {
    let kotlin = weep_run::jvm::is_row(kind)
        && command
            .args
            .iter()
            .any(|a| match a.strip_prefix("-Dexec.mainClass=") {
                Some(class) => class.ends_with("Kt"),
                None => a.ends_with("Kt.main") && !a.starts_with('-'),
            });
    match kotlin.then(|| weep_lang::language("kotlin")).flatten() {
        Some(row) => Some(format!("a.{}", row.extensions.first()?)),
        None => file_of_run_type(kind),
    }
}

/// Whether the file at `path` is of a language whose tools run under the
/// toolchain kind `kind`.
pub fn kind_owns(kind: &weep_toolchain::Kind, path: &str) -> bool {
    weep_lang::of_path(Path::new(path)).is_some_and(|row| row.toolchain == Some(kind.id))
}

/// The toolchain kinds of the table's languages, each once, in the
/// table's order.
pub fn toolchain_kinds() -> Vec<&'static weep_toolchain::Kind> {
    let mut kinds: Vec<&'static weep_toolchain::Kind> = Vec::new();
    for row in LANGUAGES {
        if let Some(kind) = row.toolchain.and_then(weep_toolchain::kind) {
            if !kinds.iter().any(|k| k.id == kind.id) {
                kinds.push(kind);
            }
        }
    }
    kinds
}

/// What of a language's row a tool stands on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rung {
    TestRunner,
    BuildTool,
    /// A build tool that runs tests under coverage.
    Coverage,
    /// A checker for the status bar's item.
    Checker,
    /// Web pack: a debugger of machine code (memory, disassembly, data
    /// breakpoints, the Rust panic's breakpoint): the adapter for native
    /// programs. Missing only where every language present that has an
    /// adapter has another one; a folder of no known language keeps the
    /// tools, as a `command` row is debugged natively.
    NativeDebug,
}

/// The actions that are a language server's own extension, each with the
/// server: Goto and the keymap leave them out of a workspace where no
/// language present has that server (rule 4 of admission). Fleet has no
/// id for clangd's switch between a source and its header.
pub const SERVER_ACTIONS: &[(&str, &str)] = &[("weep/switch-source-header", "clangd")];

/// The starts of the action ids that are a language's own, each with the
/// language: Goto leaves them out of a workspace with no file of it
/// (rule 4 of admission). A Markdown table's actions (`editor/md_table.rs`).
/// The Python pack: Fleet's console ids and WEEP's own beside them.
/// A start named with several languages is offered where any of them is
/// (the C# and F# pack's rung 6: IL and decompiled C# for C#'s and F#'s
/// assemblies, the paste of JSON as C# types for C#'s files alone).
pub const LANGUAGE_ACTIONS: &[(&str, &str)] = &[
    ("weep/markdown/", "markdown"),
    ("python/console/", "python"),
    ("weep/python/console/", "python"),
    // The C# and F# pack's rung 5: Fleet's solution ids and WEEP's
    // restore, where a solution or a project file is.
    ("dotnet/", "msbuild"),
    ("weep/dotnet/restore", "msbuild"),
    // Its rung 6: IL and decompiled C#, the JSON paste, F# Interactive,
    // EF Core's commands; the packages' check also where a solution or
    // a project file is (the build tool's "Check Packages").
    ("weep/dotnet/show-", "csharp"),
    ("weep/dotnet/show-", "fsharp"),
    ("weep/dotnet/paste-json-as-", "csharp"),
    ("weep/fsharp/interactive/", "fsharp"),
    ("weep/dotnet/ef/", "csharp"),
    ("weep/dotnet/ef/", "fsharp"),
    ("weep/dotnet/packages/", "msbuild"),
    ("weep/dotnet/packages/", "csharp"),
    ("weep/dotnet/packages/", "fsharp"),
    // The Java and Kotlin pack's rung 4: Fleet's hot code replace id.
    ("debug/reload-changed-classes", "java"),
    // Fleet's `choose-jdk`: the JDK's selector, where a file of a language
    // of the JDK kind is.
    ("choose-jdk", "java"),
    ("choose-jdk", "kotlin"),
    // The HTTP client: the environment's selector, where a request file is.
    ("weep/http/", "http"),
    // Docker: Fleet's tool ids, where a Dockerfile or a Compose file is.
    ("docker/", "dockerfile"),
    ("docker/", "dockercompose"),
];

/// The test-to-tested jump (`workspace/test_jump.rs`): offered where a
/// language present names its tests (its row's `test_names`).
pub const GOTO_TEST: &str = "weep/goto-test";

/// The test-to-tested jump's rule for the file at `path`: its row's
/// `test_names`, and the extensions of the files a counterpart is looked
/// for among (every row with the same rule: a C# test of F# code, an F#
/// test of C#). `None` for a file whose language names no tests.
pub fn test_naming(path: &Path) -> Option<(&'static [&'static str], Vec<&'static str>)> {
    let row = weep_lang::of_path(path)?;
    if row.test_names.is_empty() {
        return None;
    }
    let extensions = LANGUAGES
        .iter()
        .filter(|other| other.test_names == row.test_names)
        .flat_map(|other| other.extensions.iter().copied())
        .collect();
    Some((row.test_names, extensions))
}

/// The tools that are a language's own, each with the language: offered
/// (the `+` chooser, Goto's Tools) only where a file of it is (rule 4).
/// The Python pack's console; the C# and F# pack's F# Interactive and its
/// packages' list (a tool listed twice: offered where either is).
pub const LANGUAGE_TOOLS: &[(Tool, &str)] = &[
    (Tool::PythonConsole, "python"),
    (Tool::FsharpConsole, "fsharp"),
    (Tool::DotnetPackages, "msbuild"),
    (Tool::DotnetPackages, "csharp"),
    (Tool::DotnetPackages, "fsharp"),
    (Tool::Docker, "dockerfile"),
    (Tool::Docker, "dockercompose"),
];

/// The starts of the action ids that are a tool's on a rung, for Goto and
/// the keymap to leave them out of a workspace where no language present
/// has the rung (rule 4 of admission). An old id (`weep/cargo/*`) is
/// an alias of its new one, the same action gated where it is handled.
pub const RUNG_ACTIONS: &[(&str, Rung)] = &[
    ("weep/build/", Rung::BuildTool),
    ("weep/coverage/", Rung::Coverage),
    ("weep/linter/", Rung::Checker),
    ("weep/debug/memory/", Rung::NativeDebug),
    ("weep/debug/disassembly/", Rung::NativeDebug),
    ("weep/debug/add-data-breakpoint", Rung::NativeDebug),
    ("weep/debug/show-in-memory", Rung::NativeDebug),
];

/// The rung a tool stands on; `None` for a tool that needs no language
/// (Fleet's own, the debugger's, Smart Mode's).
pub fn rung(tool: Tool) -> Option<Rung> {
    match tool {
        Tool::Tests => Some(Rung::TestRunner),
        Tool::Coverage => Some(Rung::Coverage),
        Tool::Cargo => Some(Rung::BuildTool),
        Tool::Memory | Tool::Disassembly => Some(Rung::NativeDebug),
        _ => None,
    }
}

/// The languages present in a workspace (`weep_lang::present`): those it
/// holds a file or a manifest of.
#[derive(Clone, Debug, Default)]
pub struct Present(Vec<&'static Language>);

impl Present {
    /// From a list of files alone.
    #[cfg(test)]
    pub fn of(entries: &[String]) -> Present {
        Present(weep_lang::present(entries.iter().map(String::as_str)))
    }

    /// From the index and the files of the root folder itself, which are
    /// known before the index is built (and whatever it leaves out).
    pub fn at(root: &Path, entries: &[String]) -> Present {
        let top = root_files(root);
        Present(weep_lang::present(
            top.iter().chain(entries).map(String::as_str),
        ))
    }

    /// The run.json types debugged here, as a sentence names them: those
    /// of each present language and those sharing its toolchain and
    /// adapter (TypeScript brings JavaScript's types, C does not bring Cargo),
    /// in the table's order, then `command` ("'cargo' and 'command'").
    pub fn debug_types(&self) -> String {
        let mut types: Vec<&str> = LANGUAGES
            .iter()
            .filter(|row| row.adapter.is_some() && !row.run_types.is_empty())
            .filter(|row| {
                self.0.iter().any(|here| {
                    here.id == row.id
                        || (here.adapter == row.adapter
                            && here.toolchain.is_some()
                            && here.toolchain == row.toolchain)
                })
            })
            .flat_map(|row| row.run_types.iter().copied())
            .filter(|kind| debuggable(kind))
            .collect();
        types.push(COMMAND);
        let quoted: Vec<String> = types.iter().map(|t| format!("'{t}'")).collect();
        match quoted.split_last() {
            Some((last, rest)) if !rest.is_empty() => format!("{} and {last}", rest.join(", ")),
            _ => quoted.concat(),
        }
    }

    /// Whether rows of the run.json type `kind` are a present language's:
    /// its own, or one sharing its toolchain (an F# file brings the
    /// `dotnet` rows C#'s row holds, as both run under the .NET SDK).
    pub fn runs_type(&self, kind: &str) -> bool {
        let owner = weep_lang::of_run_type(kind);
        self.0.iter().any(|here| {
            here.run_types.contains(&kind)
                || owner.is_some_and(|o| here.toolchain.is_some() && here.toolchain == o.toolchain)
        })
    }

    /// Whether a file of the language `id` is here (a pack's parts behind
    /// the seams wait for one, `workspace/packs.rs`).
    pub fn has_language(&self, id: &str) -> bool {
        self.0.iter().any(|row| row.id == id)
    }

    /// Whether a language present has this rung.
    pub fn has(&self, rung: Rung) -> bool {
        self.0.iter().any(|row| match rung {
            Rung::TestRunner => test_runners(row).next().is_some(),
            Rung::BuildTool => build_tool(row).is_some(),
            Rung::Coverage => build_tool(row).is_some_and(|t| t.coverage.is_some()),
            Rung::Checker => checker(row).is_some(),
            Rung::NativeDebug => row.adapter == Some(weep_dap::NATIVE_ADAPTER),
        }) || (rung == Rung::NativeDebug && self.0.iter().all(|row| row.adapter.is_none()))
    }

    /// Whether `tool` is offered in this workspace (the `+` chooser,
    /// Goto's Tools): always, but for a tool on a rung no language present
    /// has (rule 4 of admission).
    pub fn offers(&self, tool: Tool) -> bool {
        let mut languages = LANGUAGE_TOOLS.iter().filter(|(t, _)| *t == tool).peekable();
        rung(tool).is_none_or(|rung| self.has(rung))
            && (languages.peek().is_none() || languages.any(|(_, id)| self.has_language(id)))
    }

    /// The starts of the action ids Goto leaves out here and the keymap
    /// does not answer: those of a tool on a rung no language present has.
    pub fn hidden_actions(&self) -> Vec<&'static str> {
        let has_server = |server: &str| self.0.iter().any(|row| row.servers.contains(&server));
        RUNG_ACTIONS
            .iter()
            .filter(|(_, rung)| !self.has(*rung))
            .map(|(start, _)| *start)
            .chain(
                SERVER_ACTIONS
                    .iter()
                    .filter(|(_, server)| !has_server(server))
                    .map(|(id, _)| *id),
            )
            .chain((!self.names_tests()).then_some(GOTO_TEST))
            .collect()
    }

    /// The starts of the action ids of [`LANGUAGE_ACTIONS`] none of whose
    /// languages is here.
    pub fn hidden_language_actions(&self) -> Vec<&'static str> {
        let mut hidden: Vec<&'static str> = Vec::new();
        for (start, _) in LANGUAGE_ACTIONS {
            let here = LANGUAGE_ACTIONS
                .iter()
                .filter(|(s, _)| s == start)
                .any(|(_, id)| self.has_language(id));
            if !here && !hidden.contains(start) {
                hidden.push(start);
            }
        }
        hidden
    }

    /// Whether a language present names its tests (`test_names`): the
    /// test-to-tested jump's rule.
    pub fn names_tests(&self) -> bool {
        self.0.iter().any(|row| !row.test_names.is_empty())
    }

    /// The places the languages present print their own way (their rows'
    /// `output_links`), for the run, test and debug output's and the
    /// terminal's links: none where no such language is here (rule 4).
    pub fn link_forms(&self) -> std::rc::Rc<[weep_terminal::links::LineForm]> {
        let mut patterns: Vec<&str> = Vec::new();
        for row in &self.0 {
            for pattern in row.output_links {
                if !patterns.contains(pattern) {
                    patterns.push(pattern);
                }
            }
        }
        patterns
            .into_iter()
            .filter_map(weep_terminal::links::LineForm::new)
            .collect()
    }

    /// Whether the manifest at `path` is read here: one whose row's
    /// manifest alone brings its language, or whose language is present
    /// (rule 4 of admission: a `pyproject.toml` waits for a `.py` file).
    /// A file that is no build tool's manifest is not.
    pub fn reads_manifest(&self, path: &Path) -> bool {
        // Every row that names it: Gradle's and Maven's files are Java's
        // and Kotlin's both.
        let here = |row: &weep_lang::Language| self.0.iter().any(|here| here.id == row.id);
        LANGUAGES.iter().any(|row| {
            row.is_manifest(path) && (row.manifest_alone || here(row))
                || is_beside(row, path) && here(row)
        })
    }

    /// The build tools of the languages present, each once, in the
    /// table's order.
    pub fn build_tools(&self) -> Vec<Arc<BuildTool>> {
        let mut tools: Vec<Arc<BuildTool>> = Vec::new();
        for (tool, _) in self.0.iter().flat_map(|row| build_tools(row)) {
            if !tools.iter().any(|t| t.id == tool.id) {
                tools.push(tool);
            }
        }
        tools
    }

    /// The registry lookups' settings keys of the build tools present
    /// ([`is_lookups_key`]).
    pub fn lookups_keys(&self) -> Vec<&'static str> {
        let mut keys: Vec<&'static str> = Vec::new();
        for help in self.0.iter().flat_map(|row| {
            row.build_tools()
                .filter_map(|(name, _)| manifest_help_named(name))
        }) {
            if !keys.contains(&help.lookups_key) {
                keys.push(help.lookups_key);
            }
        }
        // The HTTP client's rows, where a request file is.
        if self.runs_type(weep_run::http::TYPE) {
            keys.extend(HTTP_KEYS);
        }
        keys
    }

    /// What the build tool's tool is called where every tool present has a
    /// project ([`build_tool_title`]); the app asks [`titled_build_tools`].
    #[cfg(test)]
    pub fn build_tool_title(&self) -> Option<(String, &'static str)> {
        build_tool_title(&self.build_tools())
    }

    /// The checkers of the languages present, each with its language, in
    /// the table's order.
    pub fn checkers(
        &self,
    ) -> impl Iterator<Item = (&'static Language, &'static weep_lsp::checker::Checker)> + '_ {
        self.0.iter().filter_map(|row| Some((*row, checker(row)?)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn command(program: &str, args: &[&str]) -> Command {
        Command {
            program: program.into(),
            args: args.iter().map(|a| a.to_string()).collect(),
            cwd: PathBuf::from("/w"),
            env: Vec::new(),
            display: String::new(),
        }
    }

    /// An empty folder of the test's own, removed when it ends.
    struct Scratch(PathBuf);

    impl Scratch {
        fn new(name: &str) -> Scratch {
            let dir = std::env::temp_dir().join(format!("weep-pack-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            Scratch(dir)
        }

        fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn present(paths: &[&str]) -> Present {
        let entries: Vec<String> = paths.iter().map(|p| p.to_string()).collect();
        Present::of(&entries)
    }

    /// A row with test runners (the web pack) and no build tool, checker,
    /// toolchain or adapter yet.
    fn web() -> &'static Language {
        weep_lang::language("typescript").unwrap()
    }

    fn rust() -> &'static Language {
        weep_lang::language("rust").unwrap()
    }

    /// The C# and F# pack (rule 4, `docs/csharp.md`, "What makes the tools
    /// show"): a .NET folder without a C#, F# or Razor file makes none of
    /// the three languages present; since rung 5 its solution and project
    /// files bring the build tool's tool and nothing else, and the files
    /// beside them (`Directory.Build.props`, `global.json`, `NuGet.Config`)
    /// alone bring nothing.
    #[test]
    fn a_dotnet_folder_brings_its_build_tool_and_nothing_else() {
        let project = [
            "App.sln",
            "src/App/App.csproj",
            "src/Lib/Lib.fsproj",
            "Directory.Build.props",
            "global.json",
            "NuGet.Config",
            "src/App/Properties/launchSettings.json",
            "src/App/obj/project.assets.json",
        ];
        let quiet = present(&project);
        for id in ["csharp", "fsharp", "razor"] {
            assert!(!quiet.has_language(id), "{id}");
        }
        assert!(!quiet.has(Rung::TestRunner) && quiet.has(Rung::BuildTool));
        assert!(!quiet.offers(Tool::Tests) && quiet.offers(Tool::Cargo));
        assert!(!quiet.has(Rung::Checker));
        let tools: Vec<String> = quiet
            .build_tools()
            .iter()
            .map(|t| t.id.to_string())
            .collect();
        assert_eq!(tools, ["dotnet"]);
        assert_eq!(
            quiet.build_tool_title(),
            Some((".NET".to_string(), "weep/dotnet"))
        );
        // The manifests read: the solution and the project files, by
        // their extensions.
        let read = build_tools_among(&project);
        assert_eq!(read.len(), 1);
        let paths: Vec<&str> = read[0].paths.iter().map(|p| p.to_str().unwrap()).collect();
        assert_eq!(
            paths,
            ["App.sln", "src/App/App.csproj", "src/Lib/Lib.fsproj"]
        );
        // No run type of C#'s, no test runner, no manifest help's row
        // hidden: the build row and the lookups alone.
        assert!(quiet.runs_type(weep_run::dotnet::BUILD));
        assert!(!quiet.runs_type(weep_run::dotnet::PROJECT));
        assert!(!quiet.runs_type(weep_run::dotnet::TEST));
        assert!(is_lookups_key("weep.nuget.registryLookups"));
        assert!(manifest_help(Path::new("/w/src/App/App.csproj")).is_some());
        assert!(manifest_help(Path::new("/w/App.sln")).is_some());
        // The files beside them are helped in here, and bring nothing.
        for name in ["Directory.Packages.props", "Directory.Build.props"] {
            let path = Path::new("/w").join(name);
            assert!(manifest_help(&path).is_some() && quiet.reads_manifest(&path));
            assert!(!present(&[name, "a.rs"]).reads_manifest(&path));
        }
        assert!(manifest_help(Path::new("/w/Other.props")).is_none());
        assert!(!quiet.hidden_language_actions().contains(&"dotnet/"));
        // The files beside them bring nothing.
        let beside = present(&[
            "Directory.Build.props",
            "Directory.Packages.props",
            "global.json",
            "NuGet.Config",
            "src/App/Properties/launchSettings.json",
            "src/App/obj/project.assets.json",
        ]);
        assert!(!beside.has(Rung::BuildTool) && beside.build_tools().is_empty());
        assert!(beside.hidden_language_actions().contains(&"dotnet/"));
        assert!(beside
            .hidden_language_actions()
            .contains(&"weep/dotnet/restore"));
        for file in [
            "src/App/Program.cs",
            "src/Lib/Lib.fs",
            "src/App/Pages/Index.razor",
        ] {
            let with: Vec<&str> = project.iter().copied().chain([file]).collect();
            let here = present(&with);
            // Rung 3: a C# or F# file brings the Tests tool; a Razor page
            // none.
            assert_eq!(
                here.has(Rung::TestRunner),
                !file.ends_with(".razor"),
                "{file}"
            );
            assert!(here.has(Rung::BuildTool), "{file}");
            assert!(
                here.has(Rung::Coverage) && !here.has(Rung::Checker),
                "{file}"
            );
            assert_eq!(here.build_tools().len(), 1, "{file}");
            // Without a project file a source file brings no build tool.
            let alone = present(&[file]);
            assert!(!alone.has(Rung::BuildTool) && alone.build_tools().is_empty());
        }
        let here = present(&["src/App/Program.cs", "src/Lib/Lib.fs", "Pages/A.razor"]);
        assert!(here.has_language("csharp") && here.has_language("fsharp"));
        assert!(here.has_language("razor"));
        // Rung 4: C# and F# are netcoredbg's; Razor has no adapter.
        for (id, adapter) in [
            ("csharp", Some(weep_dap::NETCOREDBG)),
            ("fsharp", Some(weep_dap::NETCOREDBG)),
            ("razor", None),
        ] {
            let row = weep_lang::language(id).unwrap();
            assert_eq!(row.adapter, adapter, "{id}");
        }
        // Rung 2: C# and F# run under the .NET SDK's kind; Razor is text.
        assert_eq!(weep_lang::language("razor").unwrap().toolchain, None);
        // netcoredbg is no native debugger: the native debugger's tools
        // (Memory, Disassembly, data breakpoints) leave a .NET folder
        // (decision 3); a folder of Razor pages alone, with no adapter,
        // keeps them as plain text's does.
        assert!(!here.has(Rung::NativeDebug));
        assert!(present(&["Pages/A.razor"]).has(Rung::NativeDebug));
    }

    /// The Go pack's rungs 0 and 1 (rule 4): a Go module's files without a
    /// `.go` file (`go.mod`, `go.sum`, `go.work`, a vendor list) make only
    /// their own text rows present, which bring no tool, toolchain item,
    /// adapter or run type; a Go file makes Go present with nothing of a
    /// later rung (they are the next lanes'), so no Tests tool, no build
    /// tool and no adapter of its own.
    #[test]
    fn a_go_module_brings_nothing_and_its_files_only_text() {
        let module = [
            "go.mod",
            "go.sum",
            "go.work",
            "vendor/modules.txt",
            "tools/go.mod",
        ];
        let quiet = present(&module);
        assert!(!quiet.has_language("go"));
        for id in ["go.mod", "go.sum", "go.work"] {
            assert!(quiet.has_language(id), "{id}");
        }
        assert!(!quiet.has(Rung::TestRunner) && !quiet.has(Rung::BuildTool));
        assert!(!quiet.has(Rung::Coverage) && !quiet.has(Rung::Checker));
        assert!(!quiet.offers(Tool::Tests) && !quiet.offers(Tool::Cargo));
        assert!(quiet.build_tools().is_empty() && build_tools_among(&module).is_empty());
        assert_eq!(quiet.debug_types(), "'command'");
        assert!(!quiet.runs_type("go") && !quiet.runs_type("go-test"));
        // Rungs 2 and 5: the toolchain's kind owns no module file.
        let kind = weep_toolchain::kind("go").unwrap();
        assert!(module.iter().all(|f| !kind_owns(kind, f)));
        let with: Vec<&str> = module.iter().copied().chain(["cmd/app/main.go"]).collect();
        let here = present(&with);
        assert!(here.has_language("go"));
        // Rung 3: a Go file brings the Tests tool and the `go-test` rows.
        assert!(here.has(Rung::TestRunner) && here.offers(Tool::Tests));
        assert!(here.runs_type("go-test") && here.runs_type("go"));
        // Rung 5: the build tool's tool, called Go, over the modules, and
        // Coverage through the build tool's coverer (rung 3's `go test
        // -coverprofile`).
        assert!(here.has(Rung::BuildTool) && here.offers(Tool::Cargo));
        assert!(here.has(Rung::Coverage) && here.offers(Tool::Coverage));
        assert_eq!(
            here.build_tool_title().map(|(name, _)| name).as_deref(),
            Some("Go")
        );
        let read = build_tools_among(&with);
        assert_eq!(read.len(), 1);
        assert_eq!(read[0].tool.id, "gomod");
        assert!(read[0].tool.coverage.is_some());
        assert_eq!(
            read[0].paths,
            [
                PathBuf::from("go.mod"),
                "go.work".into(),
                "tools/go.mod".into()
            ]
        );
        // Rung 4: Delve debugs the `go` row's three types.
        assert_eq!(
            here.debug_types(),
            "'go', 'go-test', 'weep.go-attach' and 'command'"
        );
        assert!(kind_owns(kind, "cmd/app/main.go"));
        assert!(toolchain_kinds().iter().any(|k| k.id == "go"));
        for id in ["go.mod", "go.sum", "go.work"] {
            let row = weep_lang::language(id).unwrap();
            assert!(row.toolchain.is_none() && row.adapter.is_none(), "{id}");
        }
        let go = weep_lang::language("go").unwrap();
        assert_eq!(go.adapter, Some(weep_dap::DLV));
        assert_eq!(go.toolchain, Some("go"));
    }

    /// The Go pack's rung 2 (rule 4): the rows offered for main packages
    /// and the icons on `func main` come with a Go file; a module without
    /// one offers none. A `go` row is debugged by Delve (rung 4).
    #[test]
    fn gos_runs_wait_for_a_go_file() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let write = |rel: &str, text: &str| {
            let path = root.join(rel);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        };
        write("go.mod", "module example.com/weepgo\n\ngo 1.26\n");
        let main = "package main\n\nfunc main() {}\n";
        write("cmd/app/main.go", main);
        let entries = |files: &[&str]| files.iter().map(|f| f.to_string()).collect::<Vec<_>>();
        let alone = ["go.mod"];
        assert!(offered_runs(root, &entries(&alone), &[], &present(&alone)).is_empty());
        let with = ["go.mod", "cmd/app/main.go"];
        let offered = offered_runs(root, &entries(&with), &[], &present(&with));
        assert_eq!(offered.len(), 1);
        assert_eq!(
            (offered[0].kind.as_str(), offered[0].name.as_str()),
            ("go", "app")
        );
        assert_eq!(offered[0].rest["buildParams"], "./cmd/app");
        let file = root.join("cmd/app/main.go");
        assert!(runs_programs(&file));
        let launch = program_launch(&file, root).unwrap();
        assert_eq!(launch.row["type"], "go");
        assert_eq!(launch.row["buildParams"], "./cmd/app");
        assert!(launch.debug && debuggable("go"));
        let tree = weep_syntax::SyntaxTree::parse(weep_syntax::Language::Go, main).unwrap();
        let points = program_entries(&file, &tree, main);
        assert_eq!(points.len(), 1);
        assert_eq!(&main[points[0].clone()], "main");
        // The Go tool's `go build` and `go vet` rows (`command` rows) and a
        // `go` row's run read the `go` command's lines for Problems, through
        // the build tool's text lines.
        let vet = Command {
            program: "go".into(),
            args: vec!["vet".into(), "./...".into()],
            cwd: root.to_path_buf(),
            env: Vec::new(),
            display: "go vet ./...".into(),
        };
        let mut reader = text_messages(COMMAND, &vet).unwrap();
        let found = reader.feed("vet: ./cmd/app/main.go:3:14: declared and not used: x");
        assert_eq!(found.len(), 1);
        assert_eq!(
            PathBuf::from(&found[0].spans[0].file_name),
            root.join("./cmd/app/main.go")
        );
        assert!(reader.feed("# example.com/weepgo").is_empty());
        let run = Command {
            args: vec!["run".into(), "./cmd/app".into()],
            ..vet.clone()
        };
        assert!(text_messages("go", &run).is_some());
        let make = Command {
            program: "make".into(),
            ..vet
        };
        assert!(text_messages(COMMAND, &make).is_none());
    }

    /// The C# and F# pack's rung 5: MSBuild's lines of a .NET row's step,
    /// and of a `command` row that runs `dotnet build`, are the Problems
    /// tool's, each finding once; who says them is shown apart from the
    /// code.
    #[test]
    fn msbuilds_lines_are_read_from_dotnets_steps() {
        let build = Command {
            program: "dotnet".into(),
            args: vec!["build".into(), "App.sln".into(), "--no-restore".into()],
            cwd: PathBuf::from("/w"),
            env: Vec::new(),
            display: String::new(),
        };
        let line =
            "/w/src/Lib/Class1.cs(25,31): error CS0029: Cannot convert [/w/src/Lib/Lib.csproj]";
        for kind in [
            weep_run::dotnet::BUILD,
            "dotnet",
            "dotnet-test-experimental",
            COMMAND,
        ] {
            let mut reader = text_messages(kind, &build).unwrap_or_else(|| panic!("{kind}"));
            let found = reader.feed(line);
            assert_eq!(found.len(), 1, "{kind}");
            assert_eq!(found[0].code.as_deref(), Some("dotnet::CS0029"));
            // The summary's copy.
            assert!(reader.feed(line).is_empty() && reader.finish().is_empty());
        }
        assert!(is_message_source("dotnet") && is_message_source("compiler"));
        assert!(!is_message_source("go") && !is_message_source("clippy"));
        // Another type's step, and a `dotnet` line that builds nothing.
        assert!(text_messages("cargo", &build).is_none());
        let fsi = Command {
            args: vec!["fsi".into(), "s.fsx".into()],
            ..build
        };
        assert!(text_messages("weep.dotnet-fsi", &fsi).is_none());
    }

    /// The Java and Kotlin pack's rung 2 (rule 4): the rows offered per
    /// build file and the icons on a `main` come with a Java or a Kotlin
    /// file; a Gradle or Maven project's build files alone offer none.
    #[test]
    fn jvm_runs_wait_for_a_java_or_kotlin_file() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let write = |rel: &str, text: &str| {
            let path = root.join(rel);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        };
        write("settings.gradle", "include 'app'\n");
        write(
            "app/build.gradle",
            "plugins { id 'application' }\napplication { mainClass = 'demo.App' }\n",
        );
        let main = "package demo;\n\npublic class App {\n    public static void main(String[] args) {}\n}\n";
        write("app/src/main/java/demo/App.java", main);
        let kt = "package demo\n\nfun main() {}\n";
        write("app/src/main/kotlin/demo/tool.kt", kt);
        write("lone/Hello.java", "void main() {}\n");
        let entries = |files: &[&str]| files.iter().map(|f| f.to_string()).collect::<Vec<_>>();
        let alone = ["settings.gradle", "app/build.gradle", "m/pom.xml"];
        assert!(!present(&alone).runs_type("gradle"));
        assert!(offered_runs(root, &entries(&alone), &[], &present(&alone)).is_empty());
        for with in [
            [
                "settings.gradle",
                "app/build.gradle",
                "app/src/main/java/demo/App.java",
            ],
            [
                "settings.gradle",
                "app/build.gradle",
                "app/src/main/kotlin/demo/tool.kt",
            ],
        ] {
            let here = present(&with);
            for kind in ["gradle", "maven", "maven-run", "java-source-run"] {
                assert!(here.runs_type(kind), "{kind}");
            }
            let offered = offered_runs(root, &entries(&with), &[], &here);
            assert_eq!(offered.len(), 1);
            assert_eq!(
                (offered[0].kind.as_str(), offered[0].name.as_str()),
                ("gradle", "app")
            );
            assert_eq!(offered[0].rest["tasks"], serde_json::json!([":app:run"]));
        }
        // The icons: a Java class's `main` runs the application's `run`; a
        // Kotlin file's facade a task of WEEP's init script; a Java file in
        // no build `java` on the file.
        let file = root.join("app/src/main/java/demo/App.java");
        assert!(runs_programs(&file));
        let launch = program_launch(&file, root).unwrap();
        assert_eq!(launch.row["tasks"], serde_json::json!([":app:run"]));
        let tree = weep_syntax::SyntaxTree::parse(weep_syntax::Language::Java, main).unwrap();
        let points = program_entries(&file, &tree, main);
        assert_eq!(points.len(), 1);
        assert_eq!(&main[points[0].clone()], "main");
        let launch = program_launch(&root.join("app/src/main/kotlin/demo/tool.kt"), root).unwrap();
        assert_eq!(launch.row["tasks"], serde_json::json!([":app:ToolKt.main"]));
        let launch = program_launch(&root.join("lone/Hello.java"), root).unwrap();
        assert_eq!(launch.row["type"], "java-source-run");
        assert_eq!(launch.row["sourceFile"], "Hello.java");
        // Debugged where the type's adapter is named (rung 4's).
        assert_eq!(launch.debug, debuggable("java-source-run"));
        // A file with no `main` has no icon.
        write(
            "app/src/main/java/demo/Lib.java",
            "package demo;\nclass Lib {}\n",
        );
        assert!(program_launch(&root.join("app/src/main/java/demo/Lib.java"), root).is_none());
    }

    /// The Java and Kotlin pack's rung 5 (`docs/java.md`): Gradle and Maven,
    /// two build tools on one row (`more_build_tools`), whose files alone
    /// bring nothing (rule 4); beside a Java or a Kotlin file, the build
    /// tool's tool reads both, their manifests get their helps behind one
    /// lookups key, and their rows' lines reach Problems.
    #[test]
    fn gradle_and_maven_come_with_a_java_or_kotlin_file() {
        let builds = [
            "settings.gradle.kts",
            "app/build.gradle",
            "gradle/libs.versions.toml",
            "svc/pom.xml",
            "svc/core/pom.xml",
        ];
        let quiet = present(&builds);
        assert!(!quiet.has_language("java") && !quiet.has_language("kotlin"));
        assert!(!quiet.has(Rung::BuildTool) && !quiet.offers(Tool::Cargo));
        assert!(quiet.build_tools().is_empty() && build_tools_among(&builds).is_empty());
        assert!(!quiet.reads_manifest(Path::new("/w/svc/pom.xml")));
        for (file, language) in [
            ("app/src/main/java/A.java", "java"),
            ("src/main/kotlin/A.kt", "kotlin"),
        ] {
            let with: Vec<&str> = builds.iter().copied().chain([file]).collect();
            let here = present(&with);
            assert!(here.has_language(language));
            assert!(here.has(Rung::BuildTool) && here.offers(Tool::Cargo));
            let ids: Vec<String> = here
                .build_tools()
                .iter()
                .map(|t| t.id.to_string())
                .collect();
            assert_eq!(ids, ["gradle", "maven"], "{language}");
            assert_eq!(
                here.build_tool_title().map(|(name, _)| name).as_deref(),
                Some("Gradle and Maven")
            );
            let read = build_tools_among(&with);
            assert_eq!(read.len(), 2);
            assert_eq!(read[0].tool.id, "gradle");
            assert_eq!(
                read[0].paths,
                [
                    PathBuf::from("settings.gradle.kts"),
                    PathBuf::from("app/build.gradle"),
                    PathBuf::from("gradle/libs.versions.toml"),
                ]
            );
            assert_eq!(read[1].tool.id, "maven");
            assert_eq!(
                read[1].paths,
                [
                    PathBuf::from("svc/pom.xml"),
                    PathBuf::from("svc/core/pom.xml")
                ]
            );
            assert!(here.reads_manifest(Path::new("/w/svc/pom.xml")));
            assert_eq!(here.lookups_keys(), ["weep.maven.registryLookups"]);
        }
        // Each manifest is its own tool's, with its help; one key for both.
        for (manifest, tool) in [
            ("/w/pom.xml", "maven"),
            ("/w/build.gradle.kts", "gradle"),
            ("/w/settings.gradle", "gradle"),
            ("/w/gradle/libs.versions.toml", "gradle"),
        ] {
            let path = Path::new(manifest);
            assert_eq!(
                build_tool_of_manifest(path)
                    .map(|t| t.id.to_string())
                    .as_deref(),
                Some(tool),
                "{manifest}"
            );
            let help = manifest_help(path).unwrap();
            assert_eq!(
                (&*help.build_tool, help.lookups_key),
                (tool, "weep.maven.registryLookups")
            );
        }
        assert!(is_lookups_key("weep.maven.registryLookups"));
        assert!(manifest_help(Path::new("/w/gradle.properties")).is_none());
        // A Gradle or Maven row (Fleet's `gradle` and `maven` types, or a
        // `command` row of the tool) reads javac's and kotlinc's lines, and
        // Maven's own, for Problems.
        let root = Path::new("/w");
        let gradle = Command {
            program: "/w/gradlew".into(),
            args: vec![":app:build".into()],
            cwd: root.to_path_buf(),
            env: Vec::new(),
            display: "gradlew :app:build".into(),
        };
        for kind in [COMMAND, "gradle"] {
            let mut reader = text_messages(kind, &gradle).unwrap();
            let found = reader.feed("/w/app/src/main/java/A.java:5: error: cannot find symbol");
            assert_eq!(
                (found[0].spans[0].line_start, found[0].message.as_str()),
                (5, "cannot find symbol")
            );
            let found =
                reader.feed("e: file:///w/src/main/kotlin/A.kt:3:5 Unresolved reference 'x'.");
            assert_eq!(found[0].spans[0].file_name, "/w/src/main/kotlin/A.kt");
        }
        // A wrapper that lost its mode, started through `sh`.
        let through_sh = Command {
            program: "sh".into(),
            args: vec!["/w/gradlew".into(), "run".into()],
            ..gradle.clone()
        };
        assert!(text_messages("gradle", &through_sh).is_some());
        let maven = Command {
            program: "mvn".into(),
            args: vec!["-pl".into(), "core".into(), "compile".into()],
            ..gradle.clone()
        };
        for kind in [COMMAND, "maven", "maven-run"] {
            let mut reader = text_messages(kind, &maven).unwrap();
            let found =
                reader.feed("[ERROR] /w/core/src/main/java/A.java:[4,13] incompatible types");
            assert_eq!(
                (found[0].spans[0].line_start, found[0].spans[0].column_start),
                (4, 13)
            );
        }
        // Fleet's `java-source-run`: `java <file>` compiles first, and
        // javac's lines name the file as the line did.
        let source = Command {
            program: "/jdk/bin/java".into(),
            args: vec!["src/Hello.java".into()],
            ..gradle.clone()
        };
        let mut reader = text_messages("java-source-run", &source).unwrap();
        let found = reader
            .feed("src/Hello.java:3: error: incompatible types: String cannot be converted to int");
        assert_eq!(found[0].spans[0].line_start, 3);
        assert!(found[0].spans[0].file_name.ends_with("src/Hello.java"));
        // A run tab's icon: a Kotlin file's `main` shows Kotlin's.
        let kotlin_main = Command {
            program: "gradle".into(),
            args: vec![
                "--init-script".into(),
                "x.gradle".into(),
                ":ToolKt.main".into(),
            ],
            ..gradle.clone()
        };
        assert_eq!(
            file_of_step("gradle", &kotlin_main).as_deref(),
            Some("a.kt")
        );
        assert_eq!(file_of_step("gradle", &gradle).as_deref(), Some("a.java"));
        assert_eq!(file_of_step(COMMAND, &kotlin_main), None);
        // A program run with `java -jar` or a class is nobody's build.
        let jar = Command {
            args: vec!["-jar".into(), "app.jar".into()],
            ..source
        };
        assert!(text_messages("java-source-run", &jar).is_none());
        assert!(text_messages(COMMAND, &jar).is_none());
    }

    /// The join: Fleet's `gradle.autoImportOnSave` off reaches JDT LS'
    /// own key, the user's own word for it kept; a build tool's reload
    /// The Go pack: a `//go:generate` line of a Go file is a place that
    /// runs that directive alone; a test file's and another language's
    /// lines are none.
    #[test]
    fn a_go_generate_line_is_a_place_of_its_file() {
        let root = Path::new("/w");
        let text = "package p\n\n//go:generate stringer -type=Pill\ntype Pill int\n";
        let places = line_places(Path::new("/w/pills/pill.go"), root, text);
        assert_eq!(places.len(), 1);
        assert_eq!(places[0].name, 11..24);
        assert!(!places[0].launch.debug);
        let row = &places[0].launch.row;
        assert_eq!(row["type"], "command");
        assert_eq!(row["workingDir"], "pills");
        assert_eq!(row["args"][0], "generate");
        // The gutter's icon: a configuration WEEP runs, never debugs.
        let icons = crate::run_icons::place_icons(places);
        assert_eq!(icons.len(), 1);
        assert_eq!(icons[0].1.config.name, "go generate: stringer -type=Pill");
        assert!(!icons[0].1.debug);
        assert!(line_places(Path::new("/w/pills/pill_test.go"), root, text).is_empty());
        assert!(line_places(Path::new("/w/pills/pill.rs"), root, text).is_empty());
        assert!(line_places(Path::new("/w/pills/pill.c"), root, text).is_empty());
    }

    /// tells JDT LS the build file.
    /// The Go pack: Fleet's `go.imports.params` names goimports'
    /// arguments; `-local` is gopls' `local`, the user's own
    /// `weep.gopls.local` first, and no other server is told.
    #[test]
    fn goimports_local_argument_reaches_gopls() {
        use serde_json::json;
        use weep_lang::SERVERS;
        let gopls = SERVERS.iter().find(|s| s.id == "gopls").unwrap();
        let other = SERVERS.iter().find(|s| s.id == "jdtls").unwrap();
        let mut settings = serde_json::Map::new();
        let mut c = json!({});
        server_settings(gopls, &settings, &mut c);
        assert_eq!(c, json!({}));
        settings.insert("go.imports.params".into(), json!("-e -local example.com/x"));
        server_settings(gopls, &settings, &mut c);
        assert_eq!(c, json!({"local": "example.com/x"}));
        settings.insert("go.imports.params".into(), json!(["-local=corp.example"]));
        let mut c = json!({});
        server_settings(gopls, &settings, &mut c);
        assert_eq!(c, json!({"local": "corp.example"}));
        let mut own = json!({"local": "mine"});
        server_settings(gopls, &settings, &mut own);
        assert_eq!(own, json!({"local": "mine"}));
        let mut j = json!({});
        server_settings(other, &settings, &mut j);
        assert_eq!(j, json!({}));
    }

    #[test]
    fn fleets_import_key_and_a_reload_reach_jdtls() {
        use serde_json::json;
        use weep_lang::SERVERS;
        let jdtls = SERVERS.iter().find(|s| s.id == "jdtls").unwrap();
        let other = SERVERS.iter().find(|s| s.id == "kotlin-lsp").unwrap();
        let config = || json!({"configuration": {"updateBuildConfiguration": "automatic"}});
        let key = "/configuration/updateBuildConfiguration";
        let mut settings = serde_json::Map::new();
        let mut c = config();
        server_settings(jdtls, &settings, &mut c);
        assert_eq!(c.pointer(key), Some(&json!("automatic")));
        settings.insert("gradle.autoImportOnSave".into(), json!(false));
        server_settings(jdtls, &settings, &mut c);
        assert_eq!(c.pointer(key), Some(&json!("disabled")));
        let mut k = config();
        server_settings(other, &settings, &mut k);
        assert_eq!(k, config());
        settings.insert(
            "weep.jdtls.configuration.updateBuildConfiguration".into(),
            json!("interactive"),
        );
        let mut c = config();
        server_settings(jdtls, &settings, &mut c);
        assert_eq!(c, config());

        let dir = tempfile::tempdir().unwrap();
        assert!(reimport_notification(jdtls, dir.path()).is_none());
        for (name, waits) in [
            ("build.gradle", true),
            ("app/build.gradle.kts", true),
            ("settings.gradle", true),
            ("gradle.properties", true),
            ("pom.xml", false),
            ("src/main/java/App.java", false),
        ] {
            assert_eq!(waits_for_reload(jdtls, Path::new(name)), waits, "{name}");
        }
        std::fs::write(dir.path().join("pom.xml"), "<project/>").unwrap();
        let (method, params) = reimport_notification(jdtls, dir.path()).unwrap();
        assert_eq!(method, "java/projectConfigurationUpdate");
        assert!(params["uri"].as_str().unwrap().ends_with("/pom.xml"));
        assert!(reimport_notification(other, dir.path()).is_none());
        assert!(!waits_for_reload(other, Path::new("build.gradle")));
    }

    /// The Go pack's rung 3 (rule 4): the `go-test` rows offered and the
    /// runner that reads `go test` come with a Go file; a module without
    /// one offers nothing.
    #[test]
    fn gos_test_rows_wait_for_a_go_file() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        std::fs::create_dir_all(root.join("geo")).unwrap();
        std::fs::write(root.join("go.mod"), "module example.com/shapes\n").unwrap();
        let entries = |files: &[&str]| files.iter().map(|f| f.to_string()).collect::<Vec<_>>();
        let alone = ["go.mod", "go.sum"];
        let quiet = present(&alone);
        assert!(offered_runs(root, &entries(&alone), &[], &quiet).is_empty());
        let with = ["go.mod", "go.sum", "geo/area.go", "geo/area_test.go"];
        let here = present(&with);
        let offered = offered_runs(root, &entries(&with), &[], &here);
        assert_eq!(offered.len(), 1);
        assert_eq!(offered[0].kind, "go-test");
        assert_eq!(offered[0].name, "All tests in example.com/shapes");
        // A `go-test` row is the Go runner's; so is a `command` row that
        // runs `go test`, and not one that builds.
        let command = offered[0].command(root, None).unwrap();
        let runner = test_runner_for("go-test", &command).unwrap();
        assert_eq!(runner.id, "go-test");
        let typed = Command {
            program: "go".into(),
            args: vec!["test".into(), "./...".into()],
            cwd: root.to_path_buf(),
            env: Vec::new(),
            display: "go test ./...".into(),
        };
        assert_eq!(test_runner_for("command", &typed).unwrap().id, "go-test");
        let build = Command {
            args: vec!["build".into()],
            ..typed
        };
        assert!(test_runner_for("command", &build).is_none());
        // Rung 4: a `go-test` row is debugged by Delve in its test mode.
        assert!(debuggable("go-test"));
    }

    /// jig's rung 2 (rule 4): the recipes' tool, rows and icons come with
    /// a jigfile, a module file's icons with the file; what a recipe asks
    /// before it runs; nothing without one.
    #[test]
    fn jigs_recipes_wait_for_a_jigfile() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        std::fs::write(
            root.join("jigfile"),
            "mod db\n\nsay(word):\n    echo\n\n[confirm(\"Sure?\")]\nwipe:\n",
        )
        .unwrap();
        let module = "migrate:\n    echo\n";
        std::fs::write(root.join("db.jig"), module).unwrap();
        let entries = |files: &[&str]| files.iter().map(|f| f.to_string()).collect::<Vec<_>>();

        // The jigfile is on the disk and not among the files: nothing.
        let quiet = present(&["src/main.rs", "justfile", "Makefile"]);
        assert!(!quiet.runs_type("weep.jig"));
        assert!(offered_runs(root, &entries(&["justfile"]), &[], &quiet).is_empty());
        assert!(quiet.build_tools().iter().all(|t| t.id != "jig"));
        assert!(file_places(&root.join("justfile"), &quiet).is_none());

        let with = ["jigfile", "db.jig"];
        let here = present(&with);
        assert!(here.build_tools().iter().any(|t| t.id == "jig"));
        let offered = offered_runs(root, &entries(&with), &[], &here);
        let names: Vec<&str> = offered.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(names, ["jig say", "jig wipe", "jig db::migrate"]);
        assert!(!debuggable("weep.jig"));
        assert_eq!(file_of_run_type("weep.jig").as_deref(), Some("a.jig"));

        // The root's icons are its build tool's, a module's its own.
        assert!(here.reads_manifest(&root.join("jigfile")));
        assert!(build_tool_of_manifest(&root.join("jigfile")).is_some_and(|t| t.places.is_some()));
        let path = root.join("db.jig");
        assert!(manifest_part(&path) && !manifest_part(&root.join("jigfile")));
        assert!(!manifest_part(&root.join("a.rs")));
        let places = file_places(&path, &here).unwrap()(&path, root, module);
        assert_eq!(places.len(), 1);
        assert_eq!(places[0].launch.row["recipe"], "db::migrate");

        // What is asked first.
        assert_eq!(
            run_asks(&offered[0], root),
            Some(RunAsk::Arguments {
                hint: "jig say <word>".into(),
                needs: "say needs word".into(),
            })
        );
        assert_eq!(
            run_asks(&offered[1], root),
            Some(RunAsk::Confirm {
                title: "Run \u{2018}jig wipe\u{2019}?".into(),
                message: Some("Sure?".into()),
            })
        );
        assert_eq!(run_asks(&run_confirmed(&offered[1]), root), None);
        assert_eq!(run_asks(&offered[2], root), None);
    }

    /// The C# and F# pack's rung 2 (rule 4): the .NET SDK's kind, its
    /// status item and its rows, the rows offered for projects, the
    /// launch profiles' icons and the entry points' icons come with a C# or
    /// F# file alone; a solution, a project or a `launchSettings.json`
    /// alone brings none of them (the project files' tool is rung 5's).
    #[test]
    fn dotnets_runs_wait_for_a_csharp_or_fsharp_file() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let write = |rel: &str, text: &str| {
            let path = root.join(rel);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        };
        let exe = "<Project Sdk=\"Microsoft.NET.Sdk\"><PropertyGroup><OutputType>Exe</OutputType></PropertyGroup></Project>";
        write("App.sln", "");
        write("src/App/App.csproj", exe);
        let settings = "{\"profiles\": {\"App\": {\"commandName\": \"Project\"}}}";
        write("src/App/Properties/launchSettings.json", settings);
        write("src/App/Program.cs", "System.Console.WriteLine(1);\n");
        let alone = [
            "App.sln",
            "src/App/App.csproj",
            "src/App/Properties/launchSettings.json",
            "global.json",
        ];
        let entries = |files: &[&str]| files.iter().map(|f| f.to_string()).collect::<Vec<_>>();
        let quiet = present(&alone);
        let kind = weep_toolchain::kind("dotnet").unwrap();
        assert!(toolchain_kinds().iter().any(|k| k.id == "dotnet"));
        assert!(alone.iter().all(|f| !kind_owns(kind, f)));
        assert!(offered_runs(root, &entries(&alone), &[], &quiet).is_empty());
        let settings_path = root.join("src/App/Properties/launchSettings.json");
        assert!(file_places(&settings_path, &quiet).is_none());

        for file in ["src/App/Program.cs", "src/Lib/Lib.fs", "s.fsx"] {
            assert!(kind_owns(kind, file), "{file}");
            let with: Vec<&str> = alone.iter().copied().chain([file]).collect();
            let here = present(&with);
            let offered = offered_runs(root, &entries(&with), &[], &here);
            assert_eq!(offered.len(), 1, "{file}");
            assert_eq!(offered[0].kind, "dotnet");
            assert_eq!(offered[0].rest["projectPath"], "src/App/App.csproj");
            let places = file_places(&settings_path, &here).expect("profiles' icons");
            let places = places(&settings_path, root, settings);
            assert_eq!(places.len(), 1);
            // Rung 4: a profile is debugged too.
            assert!(places[0].launch.debug);
        }
        // A Razor page is no C# file of the kind's.
        assert!(!kind_owns(kind, "Pages/Index.razor"));

        // The entry points' icons: what they start, debugged too under
        // netcoredbg (rung 4) through the adapter's own start, nothing built
        // by a build tool of the table's; an F# script's runs only.
        let program = root.join("src/App/Program.cs");
        assert!(runs_programs(&program));
        let launch = program_launch(&program, root).unwrap();
        assert_eq!(launch.row["type"], "dotnet");
        assert!(launch.debug && debuggable("dotnet") && debugs_its_language("dotnet"));
        assert_eq!(adapter_name("dotnet"), Some(weep_dap::NETCOREDBG));
        assert!(debug_start("dotnet").is_some() && debug_build("dotnet").is_none());
        write("s.fsx", "printfn \"hi\"\n");
        let script = program_launch(&root.join("s.fsx"), root).unwrap();
        assert_eq!(script.row["type"], "weep.dotnet-fsi");
        assert!(!script.debug);
        // A .NET-only folder has no native debugger's tools (decision 3).
        let here = present(&["src/App/Program.cs"]);
        assert!(!here.has(Rung::NativeDebug));
        assert!(
            here.debug_types().contains("'dotnet'"),
            "{}",
            here.debug_types()
        );
        assert_eq!(file_of_run_type("weep.dotnet-fsi").as_deref(), Some("a.fs"));
        let text = "System.Console.WriteLine(1);\n";
        let tree = weep_syntax::SyntaxTree::parse(weep_syntax::Language::CSharp, text).unwrap();
        assert_eq!(
            program_entries(&program, &tree, text),
            vec![std::ops::Range { start: 0, end: 0 }]
        );
        let script = root.join("s.fsx");
        let tree =
            weep_syntax::SyntaxTree::parse(weep_syntax::Language::FSharp, "let x = 1\n").unwrap();
        assert_eq!(
            program_entries(&script, &tree, "let x = 1\n"),
            vec![std::ops::Range { start: 0, end: 0 }]
        );
        // A failed .NET run's restore said; another type's line is not read.
        let line = "error NETSDK1004: Assets file 'x' not found. [/w/App.csproj]";
        assert!(run_notice("dotnet", line, &[])
            .unwrap()
            .contains("dotnet restore /w/App.csproj"));
        assert_eq!(run_notice("command", line, &[]), None);
    }

    /// The wrapper rule's line (decision 39) comes only from a row whose
    /// program the rule chose, and only where a wrapper is passed over:
    /// a `command` row, a `java` line or a build with no wrapper say
    /// nothing. (When it is said, and its words: `weep_run::jvm`'s and
    /// `program`'s tests, with the rule's choice given.)
    #[test]
    fn a_start_notice_comes_only_from_the_rules_rows() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        std::fs::write(root.join("settings.gradle"), "").unwrap();
        let command = |program: &str| Command {
            program: program.into(),
            args: vec!["build".into()],
            cwd: root.to_path_buf(),
            env: Vec::new(),
            display: format!("{program} build"),
        };
        // No wrapper: nothing, whatever the type.
        assert_eq!(start_notice(Some("gradle"), &command("gradle")), None);
        assert_eq!(start_notice(None, &command("gradle")), None);
        // A wrapper not downloaded: a `command` row and `java` say nothing.
        let gradlew = if cfg!(windows) {
            "gradlew.bat"
        } else {
            "gradlew"
        };
        std::fs::write(root.join(gradlew), "").unwrap();
        assert_eq!(start_notice(Some("command"), &command("gradle")), None);
        assert_eq!(
            start_notice(Some("java-source-run"), &command("java")),
            None
        );
        assert_eq!(start_notice(Some("cargo"), &command("cargo")), None);
    }

    /// The Java and Kotlin pack's rung 3 (rule 4): the Tests tool, the
    /// test rows offered for Gradle projects and Maven modules and their
    /// runners come with a Java or Kotlin file; the build files alone
    /// bring none of them, and nothing runs until asked.
    #[test]
    fn jvm_tests_wait_for_a_java_or_kotlin_file() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let write = |rel: &str, text: &str| {
            let path = root.join(rel);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        };
        write("settings.gradle", "include 'app'\n");
        write("app/build.gradle", "plugins { id 'java' }\n");
        write(
            "svc/pom.xml",
            "<project><artifactId>svc</artifactId></project>",
        );
        let alone = ["settings.gradle", "app/build.gradle", "svc/pom.xml"];
        let entries = |files: &[&str]| files.iter().map(|f| f.to_string()).collect::<Vec<_>>();
        let quiet = present(&alone);
        assert!(!quiet.offers(Tool::Tests));
        assert!(offered_runs(root, &entries(&alone), &[], &quiet).is_empty());
        for file in [
            "app/src/test/java/demo/ATest.java",
            "app/src/test/kotlin/demo/ATest.kt",
        ] {
            let with: Vec<&str> = alone
                .iter()
                .copied()
                .chain([file, "svc/src/test/java/demo/STest.java"])
                .collect();
            let here = present(&with);
            assert!(here.offers(Tool::Tests), "{file}");
            let offered = offered_runs(root, &entries(&with), &[], &here);
            let shown: Vec<&str> = offered.iter().map(|r| r.name.as_str()).collect();
            assert_eq!(shown, ["All tests in app", "All tests in svc"], "{file}");
            let runners: Vec<String> = offered
                .iter()
                .map(|row| {
                    let command = row.command(root, None).unwrap();
                    test_runner_for(&row.kind, &command)
                        .expect("the Tests tool runs it")
                        .id
                        .to_string()
                })
                .collect();
            assert_eq!(runners, ["gradle-test", "surefire"]);
        }
        let java = weep_lang::language("java").unwrap();
        let kotlin = weep_lang::language("kotlin").unwrap();
        let ids: Vec<String> = test_runners(java).map(|r| r.id.to_string()).collect();
        assert_eq!(ids, ["gradle-test", "surefire"]);
        assert_eq!(test_runners(kotlin).count(), 2);
        // A Kotlin script or a build file of Groovy has no runner.
        assert_eq!(
            test_runners(weep_lang::language("kotlinscript").unwrap()).count(),
            0
        );
        assert_eq!(
            test_runners(weep_lang::language("groovy").unwrap()).count(),
            0
        );
    }

    /// The C# and F# pack's rung 3 (rule 4): the Tests tool, the test rows
    /// offered for test projects and the runner come with a C# or F# file;
    /// a test project and its solution alone bring none of them, and
    /// nothing runs until asked.
    #[test]
    fn dotnets_tests_wait_for_a_csharp_or_fsharp_file() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let write = |rel: &str, text: &str| {
            let path = root.join(rel);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        };
        let tests = "<Project Sdk=\"Microsoft.NET.Sdk\"><ItemGroup><PackageReference Include=\"Microsoft.NET.Test.Sdk\" Version=\"18.13.0\" /><PackageReference Include=\"NUnit\" Version=\"5.0.0\" /></ItemGroup></Project>";
        write("tests/Unit/Unit.csproj", tests);
        write("tests/Unit/MathTests.cs", "");
        let alone = ["All.sln", "tests/Unit/Unit.csproj", "global.json"];
        let entries = |files: &[&str]| files.iter().map(|f| f.to_string()).collect::<Vec<_>>();
        let quiet = present(&alone);
        assert!(!quiet.offers(Tool::Tests));
        assert!(!quiet.has(Rung::TestRunner));
        assert!(offered_runs(root, &entries(&alone), &[], &quiet).is_empty());
        for file in ["tests/Unit/MathTests.cs", "tests/Fs/Tests.fs"] {
            let with: Vec<&str> = alone.iter().copied().chain([file]).collect();
            let here = present(&with);
            assert!(here.offers(Tool::Tests), "{file}");
            let offered = offered_runs(root, &entries(&with), &[], &here);
            let shown: Vec<(&str, &str)> = offered
                .iter()
                .map(|r| (r.kind.as_str(), r.name.as_str()))
                .collect();
            assert_eq!(shown, [("dotnet-test-experimental", "Unit")], "{file}");
            let row = &offered[0];
            let command = row.command(root, None).unwrap();
            let runner = test_runner_for(&row.kind, &command).expect("the Tests tool runs it");
            assert_eq!(runner.id, "dotnet-test");
        }
        let cs = weep_lang::language("csharp").unwrap();
        let fs = weep_lang::language("fsharp").unwrap();
        assert!(test_runners(cs)
            .chain(test_runners(fs))
            .all(|r| r.id == "dotnet-test"));
        assert_eq!(test_runners(fs).count(), 1);
        // Rung 4: its tests are debugged (netcoredbg attached to the host).
        assert!(debuggable("dotnet-test-experimental"));
        assert!(debug_start("dotnet-test-experimental").is_some());
    }

    /// F#'s rung 1 (rule 4): a server starts only for a file of a language
    /// whose row names it, opened with Smart Mode on
    /// (`workspace/smart.rs`, `ensure_servers`). FsAutoComplete is F#'s
    /// files' alone: a solution, a project file or anything else of a .NET
    /// folder opened starts nothing.
    #[test]
    fn fsautocomplete_starts_for_an_fsharp_file_alone() {
        let servers_of = |path: &str| -> Vec<&str> {
            weep_lang::of_path(Path::new(path))
                .map(|l| l.servers().map(|s| s.id).collect())
                .unwrap_or_default()
        };
        for path in [
            "src/Lib/Lib.fs",
            "src/Lib/Lib.fsi",
            "build.fsx",
            "x.fsscript",
        ] {
            assert_eq!(servers_of(path), ["fsautocomplete"], "{path}");
        }
        for path in [
            "App.sln",
            "App.slnx",
            "src/Lib/Lib.fsproj",
            "src/App/App.csproj",
            "Directory.Build.props",
            "global.json",
            "NuGet.Config",
            ".config/dotnet-tools.json",
            ".fantomasignore",
            ".editorconfig",
            "paket.dependencies",
        ] {
            assert!(!servers_of(path).contains(&"fsautocomplete"), "{path}");
        }
        assert!(!present(&["src/Lib/Lib.fsproj", "App.sln"]).has_language("fsharp"));
    }

    /// C#'s rung 1 (rule 4): C#'s server (roslyn-ls, else csharp-ls)
    /// starts only for a C# file opened with Smart Mode on; a solution, a
    /// project file, a Razor page or anything else of a .NET folder starts
    /// nothing, and the projects it is told to load are read from the
    /// workspace's files only once it runs.
    #[test]
    fn csharps_server_starts_for_a_csharp_file_alone() {
        let servers_of = |path: &str| -> Vec<&str> {
            weep_lang::of_path(Path::new(path))
                .map(|l| l.servers().map(|s| s.id).collect())
                .unwrap_or_default()
        };
        for path in ["src/App/Program.cs", "build.csx"] {
            assert_eq!(servers_of(path), ["roslyn"], "{path}");
        }
        for path in [
            "App.sln",
            "App.slnx",
            "src/App/App.csproj",
            "src/Lib/Lib.fsproj",
            "src/App/Pages/Index.razor",
            "Views/Home.cshtml",
            "Directory.Build.props",
            "Directory.Packages.props",
            "global.json",
            "NuGet.Config",
            ".config/dotnet-tools.json",
            ".editorconfig",
        ] {
            assert!(!servers_of(path).contains(&"roslyn"), "{path}");
        }
        assert!(!present(&["src/App/App.csproj", "App.sln"]).has_language("csharp"));
    }

    #[test]
    fn rusts_row_reaches_todays_tools() {
        let runners: Vec<String> = test_runners(rust()).map(|r| r.id.to_string()).collect();
        assert_eq!(runners, ["libtest"]);
        assert_eq!(
            test_runner_of_run_type("cargo")
                .map(|r| r.id.to_string())
                .as_deref(),
            Some("libtest")
        );
        assert_eq!(
            build_tool(rust()).map(|t| t.id.to_string()).as_deref(),
            Some("cargo")
        );
        assert_eq!(adapter_name("cargo"), Some(weep_dap::LLDB_DAP));
        assert!(debug_build("cargo").is_some());
        assert_eq!(
            manifest_help(Path::new("/w/a/Cargo.toml"))
                .map(|h| h.build_tool.to_string())
                .as_deref(),
            Some("cargo")
        );
        let kinds: Vec<String> = toolchain_kinds().iter().map(|k| k.id.to_string()).collect();
        assert_eq!(kinds, ["rust", "node", "python", "dotnet", "go", "jdk"]);
        // The kind's files are the files of the languages that name it.
        let kind = toolchain_kinds()[0];
        for path in ["src/main.rs", "A.RS", "Cargo.toml", "web/app.ts", "notes"] {
            assert_eq!(kind_owns(kind, path), kind.owns(path), "{path}");
        }
        assert_eq!(file_of_run_type("cargo").as_deref(), Some("a.rs"));
    }

    #[test]
    fn every_name_in_the_table_is_implemented() {
        for row in LANGUAGES {
            for (kind, name) in row.test_runners {
                assert!(
                    weep_run::testing::runner(name).is_some(),
                    "{}: no runner {name} for '{kind}' rows",
                    row.id
                );
            }
            if let Some(name) = row.build_tool {
                assert!(
                    build_tool(row).is_some(),
                    "{}: no build tool {name}",
                    row.id
                );
                assert!(!row.manifests.is_empty(), "{}: no manifest", row.id);
            }
            if let Some(name) = row.checker {
                let checker = checker(row).unwrap_or_else(|| panic!("{}: {name}", row.id));
                assert!(
                    row.servers.contains(&checker.server),
                    "{}: {name}'s server is not the row's",
                    row.id
                );
            }
            if let Some(name) = row.toolchain {
                assert!(weep_toolchain::kind(name).is_some(), "{}: {name}", row.id);
            }
            if let Some(name) = row.adapter {
                // Known by name, installed or not.
                assert!(weep_dap::known_adapter(name), "{}: {name}", row.id);
            }
        }
    }

    #[test]
    fn a_row_without_a_rung_yields_nothing_of_it() {
        let sql = weep_lang::language("sql").unwrap();
        assert!(test_runners(sql).next().is_none());
        // Fleet's `jps-run` is IntelliJ's own build, no language's here.
        assert!(test_runner_of_run_type("jps-run").is_none());
        assert!(test_runner_of_run_type(COMMAND).is_none());
        // The web rows have a runner for each of their test types.
        let runners: Vec<String> = test_runners(web()).map(|r| r.id.to_string()).collect();
        assert_eq!(runners, ["vitest", "jest", "mocha", "node-test"]);
        assert_eq!(
            test_runner_of_run_type("jest")
                .map(|r| r.id.to_string())
                .as_deref(),
            Some("jest")
        );
        assert!(build_tool(web()).is_none());
        assert!(checker(web()).is_none());
        assert!(manifest_help(Path::new("/w/tsconfig.json")).is_none());
        assert!(manifest_help(Path::new("/w/Cargo.lock")).is_none());
        // A type no row has is no language's: not debugged, nothing built.
        for kind in ["gulp", "jps-run", ""] {
            assert_eq!(adapter_name(kind), None, "{kind}");
            assert!(!debuggable(kind));
            assert!(debug_build(kind).is_none());
            assert!(build_tool_of_run_type(kind).is_none());
            assert_eq!(file_of_run_type(kind), None);
        }
    }

    /// The web pack's step 4: `package.json` reaches the second build
    /// tool and the second manifest help, each in its own crate, and the
    /// four web languages one toolchain kind.
    #[test]
    fn package_json_reaches_the_second_build_tool() {
        let js = weep_lang::language("javascript").unwrap();
        assert_eq!(
            build_tool(js).map(|t| t.id.to_string()).as_deref(),
            Some("npm")
        );
        assert_eq!(
            build_tool_named("npm")
                .map(|t| t.words.name.to_string())
                .as_deref(),
            Some("npm")
        );
        assert_eq!(
            build_tool_named("cargo")
                .map(|t| t.id.to_string())
                .as_deref(),
            Some("cargo")
        );
        assert!(build_tool_named("ant").is_none());
        let file = Path::new("/w/web/package.json");
        assert_eq!(
            manifest_help(file)
                .map(|h| h.build_tool.to_string())
                .as_deref(),
            Some("npm")
        );
        assert_eq!(
            manifest_help(file).map(|h| h.lookups_key),
            Some("weep.npm.registryLookups")
        );
        // Python's (`weep-pyproject`), found by its build tool's name; its
        // settings row waits for the tool like npm's.
        assert_eq!(
            manifest_help_named("pyproject").map(|h| h.lookups_key),
            Some("weep.pypi.registryLookups")
        );
        assert!(is_lookups_key("weep.pypi.registryLookups"));
        // Go's (`weep-gomod`, rung 5): `go.mod` and `go.work` are its
        // manifests, read beside a Go file.
        assert_eq!(
            manifest_help_named("gomod").map(|h| h.lookups_key),
            Some("weep.go.registryLookups")
        );
        assert!(is_lookups_key("weep.go.registryLookups"));
        for manifest in ["/w/go.mod", "/w/svc/go.work"] {
            assert_eq!(
                build_tool_of_manifest(Path::new(manifest))
                    .map(|t| t.id.to_string())
                    .as_deref(),
                Some("gomod"),
                "{manifest}"
            );
            assert_eq!(
                manifest_help(Path::new(manifest))
                    .map(|h| h.build_tool.to_string())
                    .as_deref(),
                Some("gomod")
            );
        }
        assert!(!is_lookups_key("weep.other.registryLookups"));
        assert_eq!(
            build_tool_of_manifest(file)
                .map(|t| t.id.to_string())
                .as_deref(),
            Some("npm")
        );
        assert_eq!(
            build_tool_of_manifest(Path::new("/w/Cargo.toml"))
                .map(|t| t.id.to_string())
                .as_deref(),
            Some("cargo")
        );
        assert!(build_tool_of_manifest(Path::new("/w/package-lock.json")).is_none());
        // Fleet's `npm` and `node` rows are npm's kind of project's: run,
        // and debugged by the web languages' adapter, nothing built
        // first, JavaScript's icon.
        for kind in ["npm", "node"] {
            assert_eq!(
                build_tool_of_run_type(kind)
                    .map(|t| t.id.to_string())
                    .as_deref(),
                Some("npm")
            );
            assert_eq!(adapter_name(kind), Some(weep_dap::JS_DEBUG), "{kind}");
            assert!(debug_build(kind).is_none());
            assert_eq!(file_of_run_type(kind).as_deref(), Some("a.js"));
            // A `node` row may be Node's own test runner's (`--test`).
            let runner = test_runner_of_run_type(kind).map(|r| r.id.to_string());
            assert_eq!(
                runner.as_deref(),
                (kind == "node").then_some("node-test"),
                "{kind}"
            );
        }
        // A package's own checker (`docs/web/checkers.md`): npm's too, its
        // lines read; and those of a `command` row that names one.
        let check = weep_run::web_check::TYPE;
        assert_eq!(
            build_tool_of_run_type(check).map(|t| t.id.to_string()),
            Some("npm".to_string())
        );
        for (kind, program) in [(check, "node"), (COMMAND, "tsc")] {
            let mut reader = text_messages(kind, &command(program, &[])).unwrap();
            assert!(reader.colours());
            assert!(reader
                .feed("a.ts(1,2): error TS1005: ';' expected.")
                .is_empty());
            let found = reader.finish();
            assert_eq!(found[0].code.as_deref(), Some("ts::1005"));
        }
        assert!(text_messages("node", &command("node", &["main.js"])).is_none());
        assert!(!debuggable(check) && debuggable("node"));
        assert!(is_message_source("ts") && is_message_source("svelte"));
        // Coverage through the project's test runner (the web pack's
        // merge); no checker of its own, so that tool stays away.
        let here = present(&["package.json", "src/app.ts"]);
        assert!(here.has(Rung::BuildTool) && here.has(Rung::Coverage));
        assert!(!here.has(Rung::Checker));
        assert!(here.offers(Tool::Cargo) && here.offers(Tool::Coverage));
        let node = weep_toolchain::kind("node").unwrap();
        for path in ["a.js", "src/b.tsx", "c.mts", "d.cjs", "e.jsx"] {
            assert!(kind_owns(node, path) && node.owns(path), "{path}");
        }
        for path in ["package.json", "src/main.rs", "notes.md"] {
            assert!(!kind_owns(node, path), "{path}");
        }
    }

    /// The tab's rule (`docs/java.md`, the join's "Left"): the build
    /// tools of the projects found, not of every language with a file.
    #[test]
    fn the_build_tools_tool_is_named_for_the_projects_found() {
        let title = |paths: &[&str]| {
            let found = build_tools_among(paths);
            let ids: Vec<&str> = found.iter().map(|m| &*m.tool.id).collect();
            build_tool_title(&titled_build_tools(&present(paths).build_tools(), &ids))
                .map(|(name, _)| name)
        };
        // Cargo's and npm's: each alone, both where both have a project.
        assert_eq!(
            title(&["Cargo.toml", "src/main.rs"]).as_deref(),
            Some("Cargo")
        );
        assert_eq!(
            title(&["web/package.json", "web/a.ts"]).as_deref(),
            Some("npm")
        );
        assert_eq!(
            title(&["Cargo.toml", "src/main.rs", "web/package.json", "web/a.ts"]).as_deref(),
            Some("Cargo and npm")
        );
        // A Rust project with a stray script has no npm project.
        assert_eq!(
            title(&["Cargo.toml", "src/main.rs", "docs/site.js"]).as_deref(),
            Some("Cargo")
        );
        // A Gradle project is Gradle's, a Maven one Maven's, both both.
        let gradle = ["build.gradle", "src/main/java/A.java"];
        assert_eq!(title(&gradle).as_deref(), Some("Gradle"));
        assert_eq!(
            title(&["pom.xml", "src/main/java/A.java"]).as_deref(),
            Some("Maven")
        );
        assert_eq!(
            title(&["g/build.gradle.kts", "g/A.kt", "m/pom.xml", "m/A.java"]).as_deref(),
            Some("Gradle and Maven")
        );
        // Gradle's HTML test report brings JavaScript files and no npm; a
        // library's POM unpacked into the build's output no Maven.
        let built = [
            "build.gradle",
            "src/main/java/A.java",
            "build/reports/tests/test/js/report.js",
            "build/tmp/expanded/org.jacoco.agent/pom.xml",
        ];
        assert_eq!(title(&built).as_deref(), Some("Gradle"));
        // No project found: every build tool present, as before (the
        // tool must be called something).
        assert_eq!(title(&["Hello.java"]).as_deref(), Some("Gradle and Maven"));
        assert_eq!(title(&["a.js"]).as_deref(), Some("npm"));
        assert_eq!(title(&["README.md"]), None);
    }

    #[test]
    fn the_build_tools_tool_is_called_by_the_build_tools_present() {
        let title = |paths: &[&str]| present(paths).build_tool_title();
        assert_eq!(title(&["README.md", "a.ts"]), None);
        assert_eq!(
            title(&["Cargo.toml"]),
            Some(("Cargo".to_string(), "weep/cargo"))
        );
        assert_eq!(
            title(&["web/package.json", "web/a.ts"]),
            Some(("npm".to_string(), "weep/npm"))
        );
        // Both, in the table's order, under the first's icon.
        assert_eq!(
            title(&["package.json", "Cargo.toml"]),
            Some(("Cargo and npm".to_string(), "weep/cargo"))
        );
        assert_eq!(
            build_tool_action_titles("npm"),
            [
                ("weep/build/jump-to-tool", "Jump to npm Tool".to_string()),
                ("weep/build/refresh", "Refresh npm Projects".to_string()),
            ]
        );
        // Every id it retitles is an action.
        for (id, _) in build_tool_action_titles("x") {
            assert!(crate::keymap::ACTION_IDS.contains(&id), "{id}");
        }
    }

    #[test]
    fn a_configuration_goes_to_its_languages_runner() {
        let test = command("cargo", &["test", "-p", "x"]);
        let build = command("cargo", &["build"]);
        // A `cargo` row, and a `command` row that starts cargo itself.
        assert_eq!(
            test_runner_for("cargo", &test)
                .map(|r| r.id.to_string())
                .as_deref(),
            Some("libtest")
        );
        assert_eq!(
            test_runner_for(COMMAND, &test)
                .map(|r| r.id.to_string())
                .as_deref(),
            Some("libtest")
        );
        assert!(test_runner_for("cargo", &build).is_none());
        // The setting's values are the runners' own.
        assert_eq!(
            test_runner_variants(),
            [("cargo", "cargo test"), ("nextest", "cargo nextest")]
        );
        assert!(test_runner_for(COMMAND, &command("npm", &["test"])).is_none());
        // A language with several: each type's rows go to its own runner,
        // which says whether the command is a test run.
        let vitest = command("node", &["node_modules/vitest/vitest.mjs", "--run"]);
        let by = |kind: &str, command: &Command| {
            test_runner_for(kind, command).map(|r| r.id.to_string())
        };
        assert_eq!(by("vitest", &vitest).as_deref(), Some("vitest"));
        assert_eq!(by("jest", &vitest), None);
        assert_eq!(by(COMMAND, &vitest).as_deref(), Some("vitest"));
        assert_eq!(
            by("node", &command("node", &["--test"])).as_deref(),
            Some("node-test")
        );
        assert_eq!(by("node", &command("node", &["main.js"])), None);
        assert_eq!(
            test_runner_of(&test).map(|r| r.id.to_string()).as_deref(),
            Some("libtest")
        );
        assert!(test_runner_of(&build).is_none());
    }

    #[test]
    fn manifests_are_found_at_the_root_and_below_it() {
        let found = |files: &[&str]| -> Vec<(&'static str, Vec<String>)> {
            build_tools_among(files)
                .into_iter()
                .map(|m| {
                    let paths = m.paths.iter().map(|p| p.display().to_string()).collect();
                    (crate::cargo_tool::fixed(&m.tool.id), paths)
                })
                .collect()
        };
        assert_eq!(
            found(&["Cargo.toml", "README.md"]),
            [("cargo", vec!["Cargo.toml".to_string()])]
        );
        // A package in a folder below, beside a manifest no row reads.
        assert_eq!(
            found(&["go.mod", "Cargo.lock", "app/src/main.rs", "app/Cargo.toml"]),
            [("cargo", vec!["app/Cargo.toml".to_string()])]
        );
        assert!(found(&["go.mod", "Cargo.lock"]).is_empty());
        // The web pack: a repository with both shows both, each with its
        // own manifests, in the table's order.
        assert_eq!(
            found(&[
                "web/package.json",
                "Cargo.toml",
                "web/packages/ui/package.json",
                "package-lock.json"
            ]),
            [
                ("cargo", vec!["Cargo.toml".to_string()]),
                (
                    "npm",
                    vec![
                        "web/package.json".to_string(),
                        "web/packages/ui/package.json".to_string()
                    ]
                ),
            ]
        );
        assert!(found(&[]).is_empty());
        let dir = Scratch::new("root");
        assert!(root_files(dir.path()).is_empty());
        std::fs::write(dir.path().join("Cargo.toml"), "").unwrap();
        std::fs::create_dir(dir.path().join("src")).unwrap();
        assert_eq!(root_files(dir.path()), ["Cargo.toml"]);
    }

    /// The second user: a repository with two build tools shows both, each
    /// with its own manifests, and two languages naming one tool read it
    /// once.
    #[test]
    fn several_build_tools_are_read_side_by_side() {
        let files = [
            "web/package.json",
            "Cargo.toml",
            "package.json",
            "crates/a/Cargo.toml",
            "web/src/app.ts",
        ];
        let cargo: &[&str] = &["Cargo.toml"];
        let npm: &[&str] = &["package.json"];
        let found = manifests_among(&files, [("cargo", cargo), ("npm", npm), ("npm", npm)]);
        let found: Vec<(&str, Vec<&str>)> = found
            .iter()
            .map(|m| {
                (
                    m.tool,
                    m.paths.iter().map(|p| p.to_str().unwrap()).collect(),
                )
            })
            .collect();
        assert_eq!(
            found,
            [
                ("cargo", vec!["Cargo.toml", "crates/a/Cargo.toml"]),
                ("npm", vec!["package.json", "web/package.json"]),
            ]
        );
        let go: &[&str] = &["go.mod"];
        assert_eq!(manifests_among(&files, [("go", go)]).len(), 0);
        // A library's POM inside a build's output is no project.
        let found = own_manifests(
            "maven",
            vec![
                PathBuf::from("m5/pom.xml"),
                PathBuf::from(
                    "g5/build/tmp/.cache/expanded/zip_1/META-INF/maven/org.jacoco/pom.xml",
                ),
                PathBuf::from("m5/target/classes/META-INF/maven/demo/m5/pom.xml"),
            ],
        );
        assert_eq!(found, [PathBuf::from("m5/pom.xml")]);
    }

    #[test]
    fn cargo_and_command_rows_are_debugged() {
        assert!(debuggable("cargo") && debuggable(COMMAND));
        assert!(debugs_its_language("cargo") && !debugs_its_language(COMMAND));
        assert_eq!(adapter_name(COMMAND), Some(weep_dap::NATIVE_ADAPTER));
        // A plain program is launched as it is.
        assert!(debug_build(COMMAND).is_none());
        // The refusal names the types of the languages present alone
        // (quiet): no web type in a Rust workspace, no `cargo` in a web
        // one, and a TypeScript file brings the JavaScript row's types.
        for (files, types) in [
            (&["src/main.rs"][..], "'cargo' and 'command'"),
            (&["main.c", "api.hpp"][..], "'command'"),
            (&["main.cpp", "Cargo.toml"][..], "'cargo' and 'command'"),
            (&["README.md"][..], "'command'"),
            (
                &["src/app.ts"][..],
                "'npm', 'node', 'nodeAttach', 'browser', 'vitest', 'jest', 'mocha' and 'command'",
            ),
        ] {
            assert_eq!(present(files).debug_types(), types);
            assert_eq!(
                adapter("jps-run", "build all", &present(files), Path::new("/w")),
                Err(Refusal::Type(format!(
                    "WEEP debugs {types} configurations, not 'jps-run' ('build all')"
                )))
            );
        }
        let (title, _) = Refusal::Adapter(String::new()).words();
        assert_eq!(title, "No debug adapter found");
    }

    #[test]
    fn a_tool_on_a_rung_waits_for_a_language_that_has_it() {
        let gated = [Tool::Tests, Tool::Coverage, Tool::Cargo];
        // What only a native debugger fills (web pack): gone where the
        // languages present are debugged by another adapter.
        let native = [Tool::Memory, Tool::Disassembly];
        // No file of a language with these rungs: none of the tools on
        // them, every other one. A web file brings the Tests tool alone
        // (its rows have test runners; the build tool comes with a
        // `package.json`) and takes the native debugger's.
        for (here, web) in [
            (present(&[]), false),
            (present(&["README.md", "data.sql"]), false),
            (present(&["README.md", "web/app.ts", "tsconfig.json"]), true),
        ] {
            for tool in Tool::ALL {
                // No Python or F# file in any of these: no console either
                // (`LANGUAGE_TOOLS`).
                let offered = (!(gated.contains(&tool) || web && native.contains(&tool))
                    || (web && tool == Tool::Tests))
                    && !matches!(
                        tool,
                        Tool::PythonConsole
                            | Tool::FsharpConsole
                            | Tool::DotnetPackages
                            | Tool::Docker
                    );
                assert_eq!(here.offers(tool), offered, "{tool:?}");
            }
            assert_eq!(here.has(Rung::TestRunner), web);
            assert!(!here.has(Rung::BuildTool));
            assert!(!here.has(Rung::Coverage));
            let hidden = here.hidden_actions();
            assert_eq!(
                hidden[..3],
                ["weep/build/", "weep/coverage/", "weep/linter/"]
            );
            // And clangd's switch, no language present having clangd, and
            // the test jump, none naming its tests (the C# and F# pack's
            // rung 6).
            assert_eq!(
                hidden[hidden.len() - 2..],
                ["weep/switch-source-header", GOTO_TEST]
            );
            assert_eq!(hidden.len(), if web { 9 } else { 5 });
            assert!(here.build_tools().is_empty() && here.checkers().next().is_none());
        }
        // A Rust file, or its manifest alone: all of today's but another
        // language's own (the Python console).
        for here in [present(&["src/main.rs"]), present(&["Cargo.toml"])] {
            for tool in Tool::ALL {
                assert_eq!(
                    here.offers(tool),
                    !matches!(
                        tool,
                        Tool::PythonConsole
                            | Tool::FsharpConsole
                            | Tool::DotnetPackages
                            | Tool::Docker
                    ),
                    "{tool:?}"
                );
            }
            assert_eq!(
                here.hidden_actions(),
                ["weep/switch-source-header", GOTO_TEST]
            );
            let tools: Vec<String> = here
                .build_tools()
                .iter()
                .map(|t| t.id.to_string())
                .collect();
            assert_eq!(tools, ["cargo"]);
            let checkers: Vec<(&str, &str)> =
                here.checkers().map(|(row, c)| (row.id, c.id)).collect();
            assert_eq!(checkers, [("rust", "flycheck")]);
        }
    }

    /// Every id of a tool on a rung is under one of the starts, and Goto
    /// lists none of them where the rung is missing.
    #[test]
    fn a_rungs_actions_leave_goto_with_it() {
        use crate::keymap::ACTION_IDS;
        let own = |id: &&str| RUNG_ACTIONS.iter().any(|(start, _)| id.starts_with(start));
        let all: Vec<&str> = ACTION_IDS.iter().copied().filter(own).collect();
        assert_eq!(
            all,
            [
                "weep/linter/run",
                "weep/linter/cancel",
                "weep/linter/use-check",
                "weep/linter/use-clippy",
                "weep/debug/memory/jump-to-tool",
                "weep/debug/disassembly/jump-to-tool",
                "weep/debug/add-data-breakpoint",
                "weep/debug/show-in-memory",
                "weep/build/jump-to-tool",
                "weep/build/refresh",
                "weep/coverage/jump-to-tool",
                "weep/coverage/run",
                "weep/coverage/clear"
            ]
        );
        let listed = |here: &Present| -> usize {
            let hidden = here.hidden_actions();
            all.iter()
                .filter(|id| !hidden.iter().any(|start| id.starts_with(start)))
                .count()
        };
        assert_eq!(listed(&present(&["web/app.ts", "tsconfig.json"])), 0);
        // A `package.json`: the build tool's tool's two and coverage's
        // three (its test runner's coverage), nothing of the linter.
        assert_eq!(listed(&present(&["web/app.ts", "package.json"])), 5);
        assert_eq!(listed(&present(&["src/lib.rs"])), 13);
        // A folder of no language: the native debugger's four alone.
        assert_eq!(listed(&present(&["README.md"])), 4);
    }

    /// Web pack, lane `debug`.
    #[test]
    fn the_web_rows_are_debugged_by_their_own_adapter() {
        for id in [
            "typescript",
            "typescriptreact",
            "javascript",
            "javascriptreact",
        ] {
            let row = weep_lang::language(id).unwrap();
            assert_eq!(row.adapter, Some(weep_dap::JS_DEBUG), "{id}");
        }
        // Fleet's three types, read by the adapter's module, built by
        // nothing; and the other lanes' types (the web pack's merge), whose
        // run's command the module debugs, so no Debug row they show is
        // without a start.
        for kind in [
            "node",
            "nodeAttach",
            "browser",
            "npm",
            "vitest",
            "jest",
            "mocha",
        ] {
            assert_eq!(adapter_name(kind), Some(weep_dap::JS_DEBUG), "{kind}");
            assert!(debuggable(kind) && debugs_its_language(kind));
            assert!(debug_start(kind).is_some(), "{kind}");
            assert!(debug_build(kind).is_none());
        }
        // A row that is launched as a command has no such module.
        assert!(debug_start("cargo").is_none());
        assert!(debug_start(COMMAND).is_none());
    }

    #[test]
    fn a_native_debuggers_tools_wait_for_a_natively_debugged_language() {
        let native = |files: &[&str]| present(files).has(Rung::NativeDebug);
        assert!(native(&["app.ts", "lib.c"]));
        assert!(native(&["app.ts", "lib.cpp"]));
        // No language with an adapter: a `command` row is debugged natively.
        assert!(native(&[]));
        assert!(native(&["notes.md", "data.json"]));
        assert!(native(&["src/lib.rs"]));
        // Only languages another adapter debugs: nothing of LLDB's.
        assert!(!native(&["web/app.ts", "package.json"]));
        assert!(!native(&["main.js"]));
        assert!(native(&["main.js", "src/lib.rs"]));
        let js = present(&["main.js"]);
        assert!(!js.offers(Tool::Memory) && !js.offers(Tool::Disassembly));
        assert!(js.offers(Tool::Debug) && js.offers(Tool::Breakpoints));
        assert!(js.offers(Tool::ParallelStacks) && js.offers(Tool::DebuggerConsole));
        let hidden = js.hidden_actions();
        for id in [
            "weep/debug/memory/jump-to-tool",
            "weep/debug/disassembly/jump-to-tool",
            "weep/debug/add-data-breakpoint",
            "weep/debug/show-in-memory",
        ] {
            assert!(hidden.iter().any(|start| id.starts_with(start)), "{id}");
        }
        assert!(!hidden
            .iter()
            .any(|start| "weep/debug/parallel-stacks/jump-to-tool".starts_with(start)));
        let rust = present(&["src/lib.rs"]);
        assert!(rust.offers(Tool::Memory) && rust.offers(Tool::Disassembly));
        assert!(!rust
            .hidden_actions()
            .iter()
            .any(|s| s.starts_with("weep/debug/")));
    }

    #[test]
    fn a_command_row_gets_formatters_only_beside_their_language() {
        // A Rust file in the workspace: a program debugged through a
        // `command` row may be Rust's, as before the flag.
        assert!(command_formatters(&present(&["src/main.rs"])));
        assert!(command_formatters(&present(&["main.c", "Cargo.toml"])));
        assert!(command_formatters(&present(&["web/app.ts", "src/lib.rs"])));
        // None of it: a C or C++ program keeps LLDB's own summaries.
        assert!(!command_formatters(&present(&[])));
        assert!(!command_formatters(&present(&["main.c", "main.cpp"])));
        // Another language's adapter has none for a native program.
        assert!(!command_formatters(&present(&["app.ts", "package.json"])));
    }

    #[test]
    fn a_process_goes_to_the_adapter_of_a_language_present() {
        let root = Path::new("/w");
        // A Rust-only folder: every process is the native adapter's.
        assert!(attach_start(&present(&["src/lib.rs"]), "node", 7, root).is_none());
        // No JavaScript adapter on this machine: none either. With one, a
        // node process is its own, any other process is not.
        let js = present(&["main.js", "src/lib.rs"]);
        assert!(attach_start(&js, "cargo", 7, root).is_none());
        let found = attach_start(&js, "node", 7, root);
        let installed =
            weep_dap::find_adapter_in(weep_dap::JS_DEBUG, adapters_dir().as_deref()).is_some();
        assert_eq!(found.is_some(), installed);
        if let Some((adapter, start)) = found {
            assert_eq!(adapter.name, weep_dap::JS_DEBUG);
            assert!(start.is_attach());
        }
    }

    /// The joined tree (2026-12-22): the attach dialog's header names the
    /// adapter of a language present that claims the process, else LLDB,
    /// whether or not that adapter is on this machine.
    #[test]
    fn the_attach_header_names_the_processs_adapter() {
        let root = Path::new("/w");
        let rust = present(&["src/lib.rs"]);
        for process in ["node", "python3", "dotnet", "cargo"] {
            assert_eq!(attach_title(&rust, process, 7, root), "LLDB", "{process}");
        }
        let mixed = present(&["src/lib.rs", "main.js", "app.py", "Program.cs"]);
        assert_eq!(attach_title(&mixed, "node", 7, root), "js-debug");
        assert_eq!(attach_title(&mixed, "python3", 7, root), "debugpy");
        // pid 0 has no maps: a .NET process by its host's name alone.
        assert_eq!(attach_title(&mixed, "dotnet", 0, root), "netcoredbg");
        assert_eq!(attach_title(&mixed, "cargo", 0, root), "LLDB");
        // Go's: a process is Delve's by its executable's build info, which
        // this test's own process (Rust's) has not; the title is Delve's.
        let go = present(&["src/lib.rs", "main.go", "go.mod"]);
        assert_eq!(attach_title(&go, "weep", std::process::id(), root), "LLDB");
        assert_eq!(weep_dap::adapter_title(weep_dap::DLV), "Delve");
    }

    /// The Python pack, rule 4 measured as plain functions: a workspace
    /// without a Python file has nothing of Python (no toolchain item, no
    /// Tests tool from it, no Python type named, no debugpy attach), however
    /// many of a Python project's other files it holds; one `.py` file
    /// brings the rungs the row names.
    #[test]
    fn nothing_of_python_waits_without_a_python_file() {
        let py = weep_lang::language("python").unwrap();
        let kind = weep_toolchain::kind("python").unwrap();
        let root = Path::new("/w");
        let project = [
            "pyproject.toml",
            "requirements.txt",
            "setup.cfg",
            "setup.py.txt",
            ".python-version",
            "uv.lock",
            "Pipfile",
            "pytest.ini",
            "tox.ini",
            ".venv/pyvenv.cfg",
            "README.md",
        ];
        for files in [
            &project[..],
            &["src/main.rs", "pyproject.toml"][..],
            &[][..],
        ] {
            let here = present(files);
            assert!(!here.0.contains(&py), "{files:?}");
            assert!(!here.debug_types().contains("python"), "{files:?}");
            assert!(attach_start(&here, "python3", 7, root).is_none());
            for path in files {
                assert!(!kind_owns(kind, path) && !kind.owns(path), "{path}");
            }
        }
        // Without a Rust file, a Python project's files bring no tool on a
        // rung but the native debugger's (no language with an adapter), and
        // its manifests are neither read nor helped in.
        let quiet = present(&project);
        assert!(!quiet.has(Rung::TestRunner) && !quiet.has(Rung::BuildTool));
        assert!(!quiet.offers(Tool::Tests) && !quiet.offers(Tool::Cargo));
        assert!(!quiet.has(Rung::Coverage) && !quiet.offers(Tool::Coverage));
        assert!(quiet.build_tools().is_empty() && quiet.build_tool_title().is_none());
        assert!(build_tools_among(&project).is_empty());
        for manifest in ["pyproject.toml", "requirements.txt"] {
            assert!(!quiet.reads_manifest(&root.join(manifest)), "{manifest}");
        }
        // Beside a Rust project, Cargo's tool reads Cargo's manifests alone.
        let rust_too = [
            "Cargo.toml",
            "src/main.rs",
            "pyproject.toml",
            "py/requirements.txt",
        ];
        let found: Vec<String> = build_tools_among(&rust_too)
            .iter()
            .map(|m| m.tool.id.to_string())
            .collect();
        assert_eq!(found, ["cargo"]);
        let here = present(&rust_too);
        assert!(here.reads_manifest(&root.join("Cargo.toml")));
        assert!(!here.reads_manifest(&root.join("pyproject.toml")));
        assert_eq!(
            here.build_tool_title().map(|t| t.0).as_deref(),
            Some("Cargo")
        );
        // One Python file: its runner, its kind, its types, debugpy, the
        // `pyproject` build tool with Coverage; no checker, and no native
        // tools of its own.
        let here = present(&["app/main.py"]);
        assert!(here.has(Rung::TestRunner) && here.offers(Tool::Tests));
        assert!(here.has(Rung::BuildTool) && here.has(Rung::Coverage));
        assert!(here.offers(Tool::Cargo) && here.offers(Tool::Coverage));
        assert!(!here.has(Rung::Checker) && !here.has(Rung::NativeDebug));
        assert_eq!(
            here.build_tool_title(),
            Some(("Python".to_string(), "weep/file-python"))
        );
        assert_eq!(
            here.debug_types(),
            "'python', 'python-tests', 'weep.python-attach' and 'command'"
        );
        for path in ["app/main.py", "stubs/x.pyi", "gui.pyw"] {
            assert!(kind_owns(kind, path), "{path}");
        }
        // With it, its manifests at the root and below are read, and the
        // help may open on them.
        let with: Vec<&str> = project
            .iter()
            .copied()
            .chain(["app/main.py", "tools/requirements.txt"])
            .collect();
        let found: Vec<(String, Vec<String>)> = build_tools_among(&with)
            .iter()
            .map(|m| {
                let paths = m.paths.iter().map(|p| p.display().to_string()).collect();
                (m.tool.id.to_string(), paths)
            })
            .collect();
        assert_eq!(
            found,
            [(
                "pyproject".to_string(),
                vec![
                    "pyproject.toml".to_string(),
                    "requirements.txt".to_string(),
                    "tools/requirements.txt".to_string()
                ]
            )]
        );
        assert!(present(&with).reads_manifest(&root.join("pyproject.toml")));
        assert!(!present(&with).reads_manifest(&root.join("setup.cfg")));
        assert_eq!(
            build_tool_of_manifest(Path::new("/w/requirements.txt")).map(|t| t.id.clone()),
            Some("pyproject".into())
        );
        assert!(build_tool_of_run_type("python-tests").is_some_and(|t| t.coverage.is_some()));
        assert!(debug_build("python").is_none());
        assert_eq!(adapter_name("python"), Some(weep_dap::DEBUGPY));
        assert_eq!(adapter_name("python-tests"), Some(weep_dap::DEBUGPY));
        for kind in ["python", "python-tests"] {
            assert!(debug_start(kind).is_some() && debug_build(kind).is_none());
            assert_eq!(file_of_run_type(kind).as_deref(), Some("a.py"));
        }
        assert_eq!(
            test_runner_of_run_type("python-tests").map(|r| r.id.clone()),
            Some("python-tests".into())
        );
        let pytest = command("python", &["-m", "pytest", "tests"]);
        assert_eq!(
            test_runner_for("python-tests", &pytest).map(|r| r.id.clone()),
            Some("python-tests".into())
        );
        assert_eq!(
            test_runner_for(COMMAND, &pytest).map(|r| r.id.clone()),
            Some("python-tests".into())
        );
        assert!(test_runner_for("python", &command("python", &["main.py"])).is_none());
    }

    #[test]
    fn the_roots_own_files_count_before_the_index_has_them() {
        let dir = Scratch::new("coverage");
        let root = dir.path();
        assert!(!Present::at(root, &[]).offers(Tool::Cargo));
        std::fs::write(root.join("Cargo.toml"), "").unwrap();
        assert!(Present::at(root, &[]).offers(Tool::Cargo));
        assert!(Present::at(root, &[]).offers(Tool::Coverage));
        assert!(!Present::of(&[]).offers(Tool::Cargo));
    }

    /// C and C++: CMake is the build tool of its own row, its rows are
    /// debugged by LLDB after the launcher's build, and nothing of it is
    /// there before a CMake file is (rule 4 of admission).
    #[test]
    fn cmake_is_c_and_cpps_build_tool() {
        let cmake = weep_lang::language("cmake").unwrap();
        assert_eq!(
            build_tool(cmake).map(|t| t.id.clone()),
            Some("cmake".into())
        );
        assert_eq!(
            build_tool_named("cmake").map(|t| t.words.name.clone()),
            Some("CMake".into())
        );
        let manifest = Path::new("/w/CMakeLists.txt");
        assert_eq!(
            build_tool_of_manifest(manifest).map(|t| t.id.clone()),
            Some("cmake".into())
        );
        assert!(build_tool_of_manifest(manifest).unwrap().places.is_some());
        assert!(manifest_help(manifest).is_none());
        for kind in ["weep.cmake", "weep.ctest"] {
            assert_eq!(adapter_name(kind), Some(weep_dap::LLDB_DAP), "{kind}");
            assert!(debuggable(kind) && debugs_its_language(kind));
            assert!(debug_start(kind).is_none(), "launched, not configured");
            assert!(debug_build(kind).is_some());
            assert!(reads_projects_after(kind));
        }
        assert!(!reads_projects_after("cargo") && !reads_projects_after(COMMAND));
        let project = tempfile::tempdir().unwrap();
        std::fs::write(project.path().join("CMakeLists.txt"), "project(x)\n").unwrap();
        let resolved = |row: serde_json::Value| {
            let row: weep_run::RunConfig = serde_json::from_value(row).unwrap();
            row.command(project.path(), None).unwrap()
        };
        assert!(reads_projects_after_command(&resolved(
            serde_json::json!({"type": "weep.ctest", "name": "t"})
        )));
        assert!(!reads_projects_after_command(&resolved(
            serde_json::json!({"type": "command", "name": "t", "program": "x"})
        )));
        assert_eq!(
            test_runner_of_run_type("weep.ctest").map(|r| r.id.clone()),
            Some("ctest".into())
        );
        assert_eq!(
            test_runner_of_run_type("weep.cmake").map(|r| r.id.clone()),
            Some("test-binary".into())
        );
        // A launcher's step reads its compiler messages as text; a cargo
        // step's are JSON, a plain program's none.
        let call = weep_cmake::Call::new(weep_cmake::Action::Build, "/w".into(), "/w/build".into());
        let launcher = Command {
            args: call.to_args(),
            ..command("weep", &[])
        };
        assert!(text_messages("weep.cmake", &launcher).is_some());
        assert!(text_messages("cargo", &launcher).is_none());
        assert!(text_messages("weep.cmake", &command("make", &[])).is_none());

        // Rule 4: a C or C++ file alone brings neither the CMake tool nor
        // a CMake type; a C++ file its test icons' runner (the Tests tool).
        let c = present(&["src/main.c", "include/a.h"]);
        assert!(c.build_tools().is_empty() && !c.offers(Tool::Cargo));
        assert!(!c.has(Rung::TestRunner) && !c.offers(Tool::Tests));
        assert!(!c.has(Rung::Coverage));
        assert_eq!(c.debug_types(), "'command'");
        assert!(!c.hidden_actions().contains(&"weep/switch-source-header"));
        let cpp = present(&["main.cpp"]);
        assert!(cpp.has(Rung::TestRunner) && cpp.build_tools().is_empty());
        // A CMakeLists.txt: the tool, named CMake, the Tests tool and the
        // types, coverage; the switch waits for a C or C++ file.
        let with = present(&["CMakeLists.txt"]);
        let tools: Vec<String> = with
            .build_tools()
            .iter()
            .map(|t| t.id.to_string())
            .collect();
        assert_eq!(tools, ["cmake"]);
        assert_eq!(
            with.build_tool_title(),
            Some(("CMake".to_string(), "weep/cmake"))
        );
        assert!(with.offers(Tool::Cargo) && with.offers(Tool::Tests));
        assert!(with.has(Rung::Coverage) && with.has(Rung::NativeDebug));
        assert_eq!(
            with.debug_types(),
            "'weep.cmake', 'weep.ctest' and 'command'"
        );
        assert!(with.hidden_actions().contains(&"weep/switch-source-header"));
        let both = present(&["CMakeLists.txt", "src/main.cpp", "Cargo.toml"]);
        let tools: Vec<String> = both
            .build_tools()
            .iter()
            .map(|t| t.id.to_string())
            .collect();
        assert_eq!(tools, ["cargo", "cmake"]);
        assert_eq!(
            both.build_tool_title().map(|t| t.0),
            Some("Cargo and CMake".to_string())
        );
        assert!(!command_formatters(&present(&["CMakeLists.txt", "main.c"])));
    }

    #[test]
    fn clangd_is_told_of_a_folder_it_would_not_find() {
        let dir = Scratch::new("clangd");
        let root = dir.path();
        let clangd = weep_lang::server("clangd").unwrap();
        let args = |server: &weep_lang::Server, given: &[&str]| {
            let mut args: Vec<String> = given.iter().map(|a| a.to_string()).collect();
            server_arguments(server, root, &mut args);
            args
        };
        assert!(args(clangd, &[]).is_empty(), "no CMake project");
        std::fs::write(root.join("CMakeLists.txt"), "project(x)\n").unwrap();
        std::fs::write(
            root.join("CMakePresets.json"),
            r#"{"version": 3, "configurePresets": [{"name": "dev", "binaryDir": "out/dev"}]}"#,
        )
        .unwrap();
        assert!(args(clangd, &[]).is_empty(), "not configured yet");
        std::fs::create_dir_all(root.join("out/dev")).unwrap();
        std::fs::write(root.join("out/dev/compile_commands.json"), "[]").unwrap();
        let dir_arg = format!("--compile-commands-dir={}", root.join("out/dev").display());
        assert_eq!(args(clangd, &["-j=2"]), ["-j=2".to_string(), dir_arg]);
        // The user's own folder wins; another server is left alone.
        let own = ["--compile-commands-dir=/mine"];
        assert_eq!(args(clangd, &own), own);
        let ra = weep_lang::server("rust-analyzer").unwrap();
        assert!(args(ra, &[]).is_empty());
    }

    /// The C# and F# pack's rung 6 (rule 4): the IL and decompiled views
    /// where a C# or F# file is, the JSON paste where a C# file is, the test
    /// jump where a language naming its tests is, a stack frame's link form
    /// only then; a project or solution alone brings none of them.
    #[test]
    fn rung_6_waits_for_a_csharp_or_fsharp_file() {
        let quiet = present(&["App/App.csproj", "App.sln", "src/main.rs", "global.json"]);
        let hidden = quiet.hidden_language_actions();
        assert!(hidden.contains(&"weep/dotnet/show-"), "{hidden:?}");
        assert!(hidden.contains(&"weep/dotnet/paste-json-as-"));
        assert!(quiet.hidden_actions().contains(&GOTO_TEST));
        assert!(quiet.link_forms().is_empty());
        let fs = present(&["Lib/Lib.fsproj", "Lib/Main.fs"]);
        let hidden = fs.hidden_language_actions();
        assert!(!hidden.contains(&"weep/dotnet/show-"), "{hidden:?}");
        assert!(hidden.contains(&"weep/dotnet/paste-json-as-"));
        assert!(!fs.hidden_actions().contains(&GOTO_TEST));
        assert_eq!(fs.link_forms().len(), 2);
        let cs = present(&["App/Program.cs"]);
        // (Rung 5's restore waits for a project file.)
        assert!(cs
            .hidden_language_actions()
            .iter()
            .all(|h| !h.starts_with("weep/dotnet/") || *h == "weep/dotnet/restore"));
        // C# and F# share their forms (a stack frame's, MSBuild's).
        assert_eq!(present(&["a.cs", "b.fs"]).link_forms().len(), 2);
        // The jump's rule: a C# file looks among C# and F# files.
        let (names, extensions) = test_naming(Path::new("/w/Circle.cs")).unwrap();
        assert_eq!(names, ["{}Tests", "{}Test"]);
        assert!(extensions.contains(&"cs") && extensions.contains(&"fs"));
        assert!(!extensions.contains(&"razor"));
        assert!(test_naming(Path::new("/w/main.rs")).is_none());
    }

    /// The Java and Kotlin pack (`docs/java.md`, 2026-12-24): a lone
    /// file's `javac` line and its stack frames are links in the run tab,
    /// the bare name found in the folder the step ran in; only where a
    /// Java file is, and never for a name that is no file there.
    #[test]
    fn a_lone_java_files_lines_are_links_in_its_own_folder() {
        use weep_terminal::links::{find_links, Resolver, Target};
        assert!(present(&["build.gradle", "pom.xml", "a.kt"])
            .link_forms()
            .is_empty());
        let forms = present(&["plain/Bad.java"]).link_forms();
        assert_eq!(forms.len(), 1);
        let bases = [PathBuf::from("/w/plain"), PathBuf::from("/w")];
        let is_file = |p: &Path| p == Path::new("/w/plain/Bad.java");
        let resolver = Resolver {
            bases: &bases,
            home: None,
            is_file: &is_file,
            forms: &forms,
        };
        let line = "Bad.java:3: error: incompatible types: String cannot be converted to int";
        let links = find_links(line, &resolver);
        assert_eq!(links.len(), 1, "{links:?}");
        assert_eq!(links[0].range, 0..10);
        assert_eq!(
            links[0].target,
            Target::File {
                path: PathBuf::from("/w/plain/Bad.java"),
                position: Some((3, 1))
            }
        );
        let frame = find_links("\tat Bad.main(Bad.java:7)", &resolver);
        assert_eq!(frame.len(), 1, "{frame:?}");
        assert_eq!(frame[0].range, 13..23);
        // A project's frame names a file that is not in the run's folder.
        assert!(find_links("\tat demo.Calc.twice(Calc.java:12)", &resolver).is_empty());
        // A path with its folders is the link it always was.
        let deep = |p: &Path| p == Path::new("/w/src/main/java/A.java");
        let resolver = Resolver {
            is_file: &deep,
            ..resolver
        };
        let links = find_links("src/main/java/A.java:4: error: x", &resolver);
        assert_eq!(links.len(), 1);
        assert_eq!(links[0].range, 0..22);
    }

    /// A Markdown table's actions only where a Markdown file is.
    #[test]
    fn markdown_actions_wait_for_a_markdown_file() {
        assert!(present(&["src/main.rs"])
            .hidden_language_actions()
            .contains(&"weep/markdown/"));
        assert!(!present(&["README.md"])
            .hidden_language_actions()
            .contains(&"weep/markdown/"));
    }

    /// Docker (rule 4): its tool and its actions only where a Dockerfile or
    /// a Compose file is; any other YAML file brings neither.
    #[test]
    fn docker_waits_for_one_of_its_files() {
        for quiet in [present(&["a.txt", "ci.yml"]), present(&[])] {
            assert!(!quiet.offers(Tool::Docker));
            assert!(quiet.hidden_language_actions().contains(&"docker/"));
        }
        for file in ["Dockerfile", "deploy/compose.yaml"] {
            let here = present(&[file]);
            assert!(here.offers(Tool::Docker), "{file}");
            assert!(
                !here.hidden_language_actions().contains(&"docker/"),
                "{file}"
            );
        }
    }

    /// The Python pack's console (rule 4): its tool and its actions, Fleet's
    /// ids and WEEP's own, only where a Python file is; a `pyproject.toml`
    /// alone brings nothing.
    #[test]
    fn the_python_console_waits_for_a_python_file() {
        for quiet in [
            present(&["src/main.rs"]),
            present(&["pyproject.toml", "requirements.txt", ".python-version"]),
            present(&[]),
        ] {
            assert!(!quiet.offers(Tool::PythonConsole));
            let hidden = quiet.hidden_language_actions();
            assert!(hidden.contains(&"python/console/"), "{hidden:?}");
            assert!(hidden.contains(&"weep/python/console/"), "{hidden:?}");
        }
        let here = present(&["app/main.py"]);
        assert!(here.offers(Tool::PythonConsole));
        assert!(here
            .hidden_language_actions()
            .iter()
            .all(|a| !a.contains("python")));
        // Every other tool is offered as before.
        assert!(present(&["src/main.rs"]).offers(Tool::Terminal));
    }

    /// F# Interactive (the C# and F# pack's rung 6, rule 4): its tool and
    /// its actions only where an F# file is (a script included); a C#
    /// file, a solution or a project alone brings neither.
    #[test]
    fn fsharp_interactive_waits_for_an_fsharp_file() {
        for quiet in [
            present(&["App/Program.cs", "App/App.csproj"]),
            present(&["Lib/Lib.fsproj", "All.sln", "global.json"]),
            present(&["app/main.py"]),
        ] {
            assert!(!quiet.offers(Tool::FsharpConsole));
            let hidden = quiet.hidden_language_actions();
            assert!(hidden.contains(&"weep/fsharp/interactive/"), "{hidden:?}");
        }
        // The packages' list and EF Core's commands: a C# or an F# file.
        for (files, fsharp) in [
            (&["App/Program.cs"][..], false),
            (&["Lib/Lib.fs"][..], true),
        ] {
            let here = present(files);
            assert!(here.offers(Tool::DotnetPackages));
            assert_eq!(here.offers(Tool::FsharpConsole), fsharp);
            let hidden = here.hidden_language_actions();
            assert!(!hidden.contains(&"weep/dotnet/ef/"));
            assert!(!hidden.contains(&"weep/dotnet/packages/"));
        }
        // The join: a solution or a project file alone brings the
        // packages' check with the build tool (its "Check Packages"),
        // and none of EF Core's commands.
        let quiet = present(&["Lib/Lib.fsproj", "All.sln"]);
        assert!(quiet.offers(Tool::DotnetPackages));
        let hidden = quiet.hidden_language_actions();
        assert!(!hidden.contains(&"weep/dotnet/packages/"));
        assert!(hidden.contains(&"weep/dotnet/ef/"));
        let none = present(&["global.json", "src/main.rs"]);
        assert!(!none.offers(Tool::DotnetPackages));
        assert!(none
            .hidden_language_actions()
            .contains(&"weep/dotnet/packages/"));
        for here in [present(&["Lib/Lib.fs"]), present(&["scripts/build.fsx"])] {
            assert!(here.offers(Tool::FsharpConsole));
            assert!(!here.offers(Tool::PythonConsole));
            assert!(!here
                .hidden_language_actions()
                .contains(&"weep/fsharp/interactive/"));
        }
    }

    /// The HTTP client (`docs/http.md`): rule 4, and that a request's row
    /// never carries its address.
    #[test]
    fn a_request_files_icons_settings_and_action_wait_for_a_request_file() {
        let root = Path::new("/w");
        let path = root.join("api/users.http");
        let quiet = present(&["README.md", "src/main.rs", "http-client.env.json"]);
        // An open request file has its own icons wherever it lies (one
        // outside the workspace, one the index has not read yet); what is
        // the workspace's waits for the index.
        assert!(requests_file(&path));
        assert!(requests_file(Path::new("/elsewhere/a.rest")));
        assert!(file_places(&path, &quiet).is_some());
        assert!(!requests_file(&root.join("README.md")));
        assert!(file_places(&root.join("src/main.rs"), &quiet).is_none());
        assert!(!quiet.lookups_keys().iter().any(|k| HTTP_KEYS.contains(k)));
        assert!(quiet.hidden_language_actions().contains(&"weep/http/"));
        assert!(HTTP_KEYS.iter().all(|k| is_lookups_key(k)));

        for file in ["api/users.http", "x.rest"] {
            let here = present(&["README.md", file]);
            assert!(requests_file(&path), "{file}");
            // Only a request file has them.
            assert!(!requests_file(&root.join("README.md")));
            assert!(!requests_file(&root.join("http-client.env.json")));
            let places = file_places(&path, &here).expect("requests' icons");
            let text =
                "### login\nPOST http://h/login?t={{token}}\n\n###\nGET http://h/secret-path\n";
            let places = places(&path, root, text);
            assert_eq!(places.len(), 2);
            assert!(places.iter().all(|p| !p.launch.debug));
            assert_eq!(places[0].launch.row["type"], "weep.http");
            assert_eq!(places[0].launch.row["name"], "login");
            assert_eq!(places[0].launch.row["file"], "api/users.http");
            assert_eq!(places[1].launch.row["name"], "users.http #2");
            assert_eq!(places[1].launch.row["request"], "#2");
            // The rows are configurations the run tool starts, never debugged.
            let icons = crate::run_icons::place_icons(places);
            assert_eq!(icons.len(), 2);
            assert!(icons
                .iter()
                .all(|(_, g)| !g.debug && g.config.kind == "weep.http"));
            assert!(HTTP_KEYS.iter().all(|k| here.lookups_keys().contains(k)));
            assert!(!here.hidden_language_actions().contains(&"weep/http/"));
        }
        // A run's offer: only a request's run that was answered.
        let answered =
            || "GET http://h/\n\nHTTP/1.1 200 OK\na: b\n\nok\n\n1 ms, 2 bytes\n".to_string();
        let refused = || "GET {{x}}\nNot sent: no value for {{x}}.\n".to_string();
        assert_eq!(run_offer("weep.http", &answered), Some("Open response"));
        assert_eq!(run_offer("weep.http", &refused), None);
        assert_eq!(run_offer("command", &answered), None);
    }

    /// Docker (`docs/docker.md`): rule 4, and the run icons of its files.
    #[test]
    fn dockers_tool_and_icons_wait_for_its_files() {
        let root = Path::new("/w");
        let quiet = present(&["README.md", "config.yaml", "k8s/deploy.yml"]);
        assert!(!quiet.offers(Tool::Docker));
        for file in ["Dockerfile", "api/Dockerfile.dev", "docker-compose.yml"] {
            assert!(present(&[file]).offers(Tool::Docker), "{file}");
        }
        assert!(file_places(&root.join("config.yaml"), &quiet).is_none());

        let places = |name: &str, text: &str| {
            let path = root.join(name);
            file_places(&path, &quiet).expect("icons")(&path, root, text)
        };
        let build = places("api/Dockerfile", "# x\nARG V=1\nFROM a:$V\nFROM b\n");
        assert_eq!(build.len(), 1);
        assert_eq!(build[0].launch.row["type"], "docker-build");
        let up = places(
            "compose.yaml",
            "services:\n  web:\n    image: a\n  db:\n    image: b\n",
        );
        assert!(up.len() >= 2);
        assert!(up
            .iter()
            .all(|p| p.launch.row["type"] == "docker-compose-up"));
        let icons = crate::run_icons::place_icons(up);
        assert!(icons.iter().all(|(_, g)| !g.debug));

        // The icon of a started row: its language's file, by name alone too.
        assert_eq!(
            file_of_run_type("docker-run").as_deref(),
            Some("a.dockerfile")
        );
        assert_eq!(
            file_of_run_type("docker-compose-up").as_deref(),
            Some("compose.yaml")
        );
    }
}
