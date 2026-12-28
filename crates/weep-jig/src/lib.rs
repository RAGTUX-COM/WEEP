//! jig's command files for WEEP's common tools, free of gpui (jig's rung
//! 2, `docs/roadmap.md`): a build tool behind `weep_cargo::build`.
//!
//! - [`read`]: a jigfile with what it imports and its modules, as jig's
//!   own loader finds them (`mod`, `import`, the root of a module file).
//! - [`project`]: the recipes as the build tool's tool shows them, by
//!   group and module, private ones left out as `jig --list` leaves them,
//!   and the run icons of a jigfile's text.
//! - [`rows`]: WEEP's own run.json type `weep.jig`, the `jig` command line
//!   a row makes, the rows offered, and what a row's recipe asks before it
//!   runs.
//!
//! Reading starts nothing, `jig` neither: the text is read through WEEP's
//! own grammar, so no recipe, no backtick and no shell runs, and the tree
//! is there without jig installed. What jig finds wrong in a file is its
//! server's to say (`jig --lsp`).

pub mod project;
pub mod read;
pub mod rows;

use std::borrow::Cow;
use std::sync::{Arc, LazyLock};
use weep_cargo::{BuildTool, Loader};

/// jig's row: the table's name `jig` (`weep_lang`).
pub const JIG: BuildTool = BuildTool {
    id: Cow::Borrowed("jig"),
    words: project::WORDS,
    loader: Loader::Native(project::load),
    with_messages: |_| None,
    coverage: None,
    places: Some(project::places),
    text_lines: None,
};

/// The build tool with this name: jig's, or none.
pub fn build_tool(id: &str) -> Option<Arc<BuildTool>> {
    static TOOL: LazyLock<Arc<BuildTool>> = LazyLock::new(|| Arc::new(JIG));
    (id == JIG.id).then(|| TOOL.clone())
}
