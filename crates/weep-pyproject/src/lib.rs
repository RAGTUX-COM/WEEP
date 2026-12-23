//! The Python pack's rung 5 (`docs/python.md`): `pyproject.toml` and
//! `requirements.txt` for the common tools, free of gpui, as `weep-npm` is
//! for `package.json`.
//!
//! Two lanes fill it: `lane/py-build` (the project behind the build tool's
//! seam and Coverage) and `lane/py-help` (the manifests read with char
//! ranges and version help over PyPI behind `weep_crates::Helper`).
//!
//! `lane/py-build`'s part:
//!
//! - [`mod@project`]: a folder's `pyproject.toml` (else `requirements.txt`)
//!   as a `weep_cargo::build::Project`: the package, its entry points run
//!   under the workspace's interpreter, its install on a click, its
//!   extras and dependency groups as check boxes, its requirements files,
//!   a uv workspace's members nested.
//! - [`cover`]: pytest under pytest-cov, unittest under coverage.py, read
//!   as lcov: the Coverage tool's run.
//!
//! [`build_tool`] is how the app finds it by the name the language table
//! gives (`pyproject`), beside `weep_cargo::build_tool`.

// The manifests' help over PyPI.
pub mod help;
pub mod installed;
pub mod manifest;
pub mod registry;
pub mod spec;

pub use help::PyHelp;

/// The manifest help of the build tool with this name, of this crate's
/// (`pyproject`, the name Python's row gives its build tool), beside
/// `weep_crates::help` and `weep_npm::manifest_help`.
pub fn manifest_help(build_tool: &str) -> Option<std::sync::Arc<weep_crates::Help>> {
    static HELPS: std::sync::LazyLock<[std::sync::Arc<weep_crates::Help>; 1]> =
        std::sync::LazyLock::new(|| [std::sync::Arc::new(help::HELP)]);
    HELPS.iter().find(|h| h.build_tool == build_tool).cloned()
}

#[cfg(test)]
mod help_tests {
    #[test]
    fn the_tables_name_finds_the_help() {
        let help = super::manifest_help("pyproject").unwrap();
        assert_eq!(help.lookups_key, "weep.pypi.registryLookups");
        assert!(super::manifest_help("npm").is_none());
        // Beside cargo's, not in its place.
        assert!(weep_crates::help("pyproject").is_none());
    }
}
pub mod cover;
pub mod project;

use std::borrow::Cow;
use std::sync::{Arc, LazyLock};
use weep_cargo::{BuildTool, Loader};

/// Python's kind of project as a build tool of the common tool: no
/// compiler messages to read; the entry points and task runners' scripts
/// of `pyproject.toml`'s text as places ([`project::places`]); its
/// coverage is pytest-cov's or coverage.py's ([`cover`]).
pub const PYPROJECT: BuildTool = BuildTool {
    id: Cow::Borrowed("pyproject"),
    words: project::WORDS,
    loader: Loader::Native(project::load),
    with_messages: |_| None,
    coverage: Some(cover::COVERER),
    places: Some(project::places),
    text_lines: None,
};

/// The build tools this crate has.
pub fn build_tools() -> &'static [Arc<BuildTool>] {
    static TOOLS: LazyLock<[Arc<BuildTool>; 1]> = LazyLock::new(|| [Arc::new(PYPROJECT)]);
    &*TOOLS
}

/// The build tool with this name, of this crate's.
pub fn build_tool(id: &str) -> Option<Arc<BuildTool>> {
    build_tools().iter().find(|t| t.id == id).cloned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_tables_name_finds_the_build_tool() {
        let tool = build_tool("pyproject").unwrap();
        assert_eq!(tool.words.name, "Python");
        assert!(tool.coverage.is_some() && tool.places.is_some());
        assert!((tool.with_messages)(&["install".to_string()]).is_none());
        assert!(build_tool("npm").is_none());
        // Beside cargo's, not in its place.
        assert!(weep_cargo::build_tool("pyproject").is_none());
    }
}
