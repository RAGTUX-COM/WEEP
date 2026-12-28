//! CMake for WEEP's common tools, free of gpui (C and C++, `docs/c-cpp.md`):
//! the third build tool behind `weep_cargo::build`, after cargo and npm.
//!
//! - [`api`]: CMake's file API, the query WEEP writes and the reply it
//!   reads (targets, kinds, sources, artifacts).
//! - [`presets`]: `CMakePresets.json` and `CMakeUserPresets.json`.
//! - [`folder`]: where a project is built, decided from files: a preset's
//!   `binaryDir`, a folder already configured, else WEEP's own `build`.
//! - [`project`]: the project as the build tool's tool shows it.
//! - [`places`]: the run icons of a `CMakeLists.txt`'s `add_executable`
//!   and `add_test` lines.
//! - [`rows`]: WEEP's own run.json types `weep.cmake` and `weep.ctest`,
//!   and the launcher's call a row makes.
//! - [`call`] and [`launcher`]: the one process a CMake target's run,
//!   build, debug build or CTest run starts: WEEP's own program, which
//!   configures when the folder needs it, builds, then runs.
//! - [`cover`]: a coverage run's instrumented build beside the user's, and
//!   what gcov or llvm-cov read of it.
//! - [`databases`]: Fleet's list of compilation databases for clangd.
//! - [`discovered`]: CTest's tests matched to the GoogleTest tests they
//!   run, with their places.
//! - [`messages`]: the compilers' and CMake's messages for the Problems
//!   tool, in GCC's, Clang's and MSVC's forms.
//!
//! Nothing here starts CMake but the launcher, which runs on the user's
//! act alone (rule 4 of admission): reading a project reads files.

pub mod api;
pub mod call;
pub mod cover;
pub mod databases;
pub mod discovered;
pub mod folder;
pub mod launcher;
pub mod messages;
pub mod places;
pub mod presets;
pub mod project;
pub mod rows;

pub use api::{Framework, Reply, Target, TargetKind};
pub use call::{Action, Call};
pub use folder::{top_source, BuildDir};
pub use presets::Presets;

use std::borrow::Cow;
use std::sync::{Arc, LazyLock};
use weep_cargo::{BuildTool, Loader};

/// CMake's row: the table's name `cmake` (`weep_lang`), read by
/// [`project::load`], its manifest's places for the gutter. A build's
/// messages are text, read by [`messages::Reader`] (no format to ask
/// for). Its coverage is `weep_run::cmake::build_tool`'s to add: a
/// row is resolved there.
pub const CMAKE: BuildTool = BuildTool {
    id: Cow::Borrowed("cmake"),
    words: project::WORDS,
    loader: Loader::Native(project::load),
    with_messages: |_| None,
    coverage: None,
    places: Some(places::places),
    text_lines: None,
};

/// The build tools this crate has.
pub fn build_tools() -> &'static [Arc<BuildTool>] {
    static TOOLS: LazyLock<[Arc<BuildTool>; 1]> = LazyLock::new(|| [Arc::new(CMAKE)]);
    &*TOOLS
}

/// The build tool with this name: CMake's, or none.
pub fn build_tool(id: &str) -> Option<Arc<BuildTool>> {
    build_tools().iter().find(|t| t.id == id).cloned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cmake_is_found_by_the_tables_name() {
        assert_eq!(
            build_tool("cmake").map(|t| t.words.name.clone()),
            Some("CMake".into())
        );
        assert!(build_tool("cargo").is_none());
        let tool = build_tool("cmake").unwrap();
        assert!((tool.with_messages)(&["--build".into()]).is_none());
        assert!(tool.coverage.is_none() && tool.places.is_some());
    }
}
