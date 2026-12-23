//! WEEP's cargo model, free of gpui (M9): what the Cargo tool, the build
//! output and the coverage table show, and the commands behind them.
//!
//! - [`metadata`]: `cargo metadata` as a workspace of member packages, their
//!   targets, features and direct dependencies, loaded on a worker thread;
//!   the cargo arguments a target row runs.
//! - [`features`]: the features chosen per package, what each enables, the
//!   rules of a checkbox, and the translation to rust-analyzer's
//!   `rust-analyzer.cargo.features` and `rust-analyzer.cargo.noDefaultFeatures`.
//! - [`messages`]: cargo's JSON messages (`--message-format=json` and
//!   `json-diagnostic-rendered-ansi`): diagnostics with spans, children and
//!   the compiler's suggested replacements as char-range fixes.
//! - [`coverage`]: the commands of a coverage run (`cargo llvm-cov`, or
//!   `-C instrument-coverage` with `llvm-profdata` and `llvm-cov`), the tools
//!   found, and lcov as per-line hits with per-file and total percentages.
//!
//! M12: what the tools draw is no longer cargo's shape. [`build`] is what
//! the build tool's tool and the Coverage tool ask of any build tool (a
//! tree of nodes with what each starts and its check boxes, a coverage
//! run as per-line hits), [`project`] cargo's side of it, and
//! [`BuildTool`] the row a build tool is found by: a native one, or one
//! supplied at run time ([`register`], a [`build::External`] such as a
//! pack's component through `weep-plugin`), named `<pack-id>:<name>`
//! (`docs/plugins.md`, "Seams").
//!
//! Every process goes through [`command::CargoCommand`] and, where the app
//! must not wait, [`job::Job`] (a worker thread that answers through a
//! channel and wakes its owner, as `weep-run`'s `Run` does).

pub mod build;
pub mod command;
pub mod coverage;
pub mod features;
pub mod job;
pub mod messages;
pub mod metadata;
pub mod project;

pub use command::CargoCommand;
pub use job::Job;

use std::borrow::Cow;
use std::path::Path;
use std::sync::{Arc, LazyLock, RwLock};

/// A build tool, by the name the language table gives it
/// (`weep_lang::Language::build_tool`): what the build tool's tool, a run
/// tab and the Coverage tool ask of one. What it reads is a
/// [`build::Project`], the same shape for every build tool.
#[derive(Clone, Debug)]
pub struct BuildTool {
    /// The table's name for it.
    pub id: Cow<'static, str>,
    /// What the tool says and shows for it.
    pub words: build::Words,
    /// Reads the project of the manifest in a folder ([`BuildTool::load`]).
    pub loader: Loader,
    /// A build's arguments with the tool's machine-read messages asked
    /// for, where the arguments start a build and ask for no format of
    /// their own: a run tab reads the compiler's fixes from them.
    pub with_messages: fn(&[String]) -> Option<Vec<String>>,
    /// How it runs tests under coverage, when it can.
    pub coverage: Option<build::Coverer>,
    /// What in its manifest's own text starts something, for the gutter's
    /// run icons (a `package.json`'s scripts); `None` where a manifest
    /// names nothing to run (cargo's targets are the tool's rows and the
    /// language server's runnables).
    pub places: Option<build::Places>,
    /// Where its steps print findings as text lines of one form, what a
    /// run tab reads of them ([`build::TextLines`]).
    pub text_lines: Option<build::TextLines>,
}

/// How a build tool reads a project.
#[derive(Clone)]
pub enum Loader {
    Native(fn(&Path) -> build::Loaded),
    External(Arc<dyn build::External>),
}

impl std::fmt::Debug for Loader {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Loader::Native(_) => "Loader::Native",
            Loader::External(_) => "Loader::External",
        })
    }
}

impl BuildTool {
    /// The project of the manifest in the folder `dir`. Blocking.
    pub fn load(&self, dir: &Path) -> build::Loaded {
        match &self.loader {
            Loader::Native(load) => load(dir),
            Loader::External(external) => external.load(dir),
        }
    }

    /// The build tool `id` (`<pack-id>:<name>`) of an [`build::External`]:
    /// no machine-read messages, no coverage, no places in its manifest.
    pub fn external(
        id: &str,
        words: build::Words,
        external: Arc<dyn build::External>,
    ) -> BuildTool {
        BuildTool {
            id: Cow::Owned(id.to_string()),
            words,
            loader: Loader::External(external),
            with_messages: |_| None,
            coverage: None,
            places: None,
            text_lines: None,
        }
    }
}

/// The build tools supplied at run time, in the order they came.
static SUPPLIED: RwLock<Vec<Arc<BuildTool>>> = RwLock::new(Vec::new());

/// Adds a build tool supplied at run time, in place of one of the same
/// name. Its name is `<pack-id>:<name>`: one without a `:` is refused, so
/// that no native name (cargo's, npm's) can be taken.
pub fn register(tool: BuildTool) -> Result<(), String> {
    if !supplied_name(&tool.id) {
        return Err(format!(
            "the build tool `{}` is not named `<pack-id>:<name>`",
            tool.id
        ));
    }
    let mut supplied = SUPPLIED.write().unwrap_or_else(|e| e.into_inner());
    supplied.retain(|t| t.id != tool.id);
    supplied.push(Arc::new(tool));
    Ok(())
}

/// Takes away the build tool supplied at run time with this name.
pub fn unregister(id: &str) {
    let mut supplied = SUPPLIED.write().unwrap_or_else(|e| e.into_inner());
    supplied.retain(|t| t.id != id);
}

/// Whether `name` is one a seam takes from the run time: `<pack-id>:<name>`,
/// both parts there.
pub fn supplied_name(name: &str) -> bool {
    name.split_once(':')
        .is_some_and(|(pack, own)| !pack.is_empty() && !own.is_empty())
}

/// Every build tool WEEP knows here: cargo, then those supplied at run
/// time.
pub fn build_tools() -> Vec<Arc<BuildTool>> {
    static NATIVE: LazyLock<Arc<BuildTool>> = LazyLock::new(|| Arc::new(CARGO));
    let supplied = SUPPLIED.read().unwrap_or_else(|e| e.into_inner());
    std::iter::once(NATIVE.clone())
        .chain(supplied.iter().cloned())
        .collect()
}

/// The build tool with this name.
pub fn build_tool(id: &str) -> Option<Arc<BuildTool>> {
    build_tools().into_iter().find(|t| t.id == id)
}

/// Rust's.
pub const CARGO: BuildTool = BuildTool {
    id: Cow::Borrowed("cargo"),
    words: project::WORDS,
    loader: Loader::Native(project::load),
    with_messages: messages::with_json_messages,
    coverage: Some(project::COVERER),
    places: None,
    text_lines: None,
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_build_tool_is_found_by_the_tables_name() {
        let cargo = build_tool("cargo").unwrap();
        assert_eq!(cargo.id, "cargo");
        assert_eq!(cargo.words.name, "Cargo");
        assert!(build_tool("npm").is_none());
        assert!(build_tool("pack:cargo").is_none());
        let args =
            |words: &[&str]| -> Vec<String> { words.iter().map(|w| w.to_string()).collect() };
        // A build asks for JSON messages; a line with its own format does not.
        assert!((cargo.with_messages)(&args(&["build"])).is_some());
        let coverage = cargo.coverage.unwrap();
        assert_eq!(coverage.all.0, "cargo test --workspace");
        for t in build_tools() {
            assert_eq!(build_tool(&t.id).map(|x| x.id.clone()), Some(t.id.clone()));
        }
    }

    /// The second user of the shape (`build::scripts`, tests only): a
    /// build tool with no messages and no coverage is a row like cargo's.
    #[test]
    fn a_build_tool_without_coverage_is_a_row_too() {
        let scripts = BuildTool {
            id: "scripts".into(),
            words: build::scripts::WORDS,
            loader: Loader::Native(build::scripts::load),
            with_messages: |_| None,
            coverage: None,
            places: None,
            text_lines: None,
        };
        assert!(scripts.coverage.is_none());
        assert!(scripts.load(Path::new("/nonexistent")).is_err());
        assert_eq!(scripts.words.units, "Projects");
    }

    /// A build tool supplied at run time, as a pack's would be: its
    /// names, words, actions and presets are its own strings.
    #[derive(Debug)]
    struct Fixed {
        root: std::path::PathBuf,
    }

    impl build::Project for Fixed {
        fn root(&self) -> &Path {
            &self.root
        }
        fn covers(&self, manifest: &Path) -> bool {
            manifest == self.root.join("build.zig")
        }
        fn tree(&self, _: &build::Choices) -> Vec<build::Node> {
            vec![build::Node {
                id: "exe".into(),
                label: "app".into(),
                actions: vec![build::Action {
                    id: Cow::Owned(format!("{}-run", "zig")),
                    kind: build::ActionKind::Run,
                    label: "Run 'app'".into(),
                }],
                ..build::Node::default()
            }]
        }
        fn presets(&self) -> Cow<'static, [build::Preset]> {
            Cow::Owned(vec![build::Preset {
                id: Cow::Owned("release".into()),
                label: Cow::Owned("Release Mode".into()),
            }])
        }
        fn launch(&self, _: &build::Choices, node: &str, action: &str) -> Option<build::Launch> {
            Some(build::Launch {
                row: serde_json::json!({"name": node, "type": "command", "program": action}),
                debug: false,
            })
        }
    }

    struct Double;

    impl build::External for Double {
        fn load(&self, dir: &Path) -> build::Loaded {
            if dir.as_os_str().is_empty() {
                return Err("no manifest".into());
            }
            Ok(Arc::new(Fixed {
                root: dir.to_path_buf(),
            }))
        }
    }

    #[test]
    fn a_build_tool_supplied_at_run_time_is_found_by_name_and_read() {
        let words = build::Words::named("Zig", "build.zig");
        let tool = BuildTool::external("double:zig", words, Arc::new(Double));
        register(tool).unwrap();
        let found = build_tool("double:zig").unwrap();
        assert_eq!(found.words.name, "Zig");
        assert_eq!(
            found.words.empty,
            "Open a folder with a build.zig to see its projects"
        );
        assert!(found.coverage.is_none() && found.places.is_none());
        assert!((found.with_messages)(&["build".to_string()]).is_none());
        assert!(build_tools().iter().any(|t| t.id == "double:zig"));

        let project = found.load(Path::new("/w")).unwrap();
        assert!(project.covers(Path::new("/w/build.zig")));
        let tree = project.tree(&serde_json::Value::Null);
        let action = tree[0].primary().unwrap();
        assert_eq!(action.id, "zig-run");
        assert_eq!(project.presets()[0].label, "Release Mode");
        let launch = project
            .launch(&serde_json::Value::Null, "exe", &action.id)
            .unwrap();
        assert_eq!(launch.row["program"], "zig-run");
        assert!(found.load(Path::new("")).is_err());

        // Gone with its pack; a name without its pack's is refused.
        unregister("double:zig");
        assert!(build_tool("double:zig").is_none());
        let bare = BuildTool::external("cargo", build::Words::named("x", "x"), Arc::new(Double));
        assert!(register(bare).is_err());
        assert!(!supplied_name(":zig") && !supplied_name("double:") && supplied_name("a:b"));
        assert_eq!(build_tool("cargo").unwrap().id, "cargo");
    }
}
