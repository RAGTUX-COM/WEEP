//! Fish's grammar for tree-sitter: ram02z/tree-sitter-fish at b7f1d68 (`Cargo.toml`).

use tree_sitter_language::LanguageFn;

extern "C" {
    fn tree_sitter_fish() -> *const ();
}

/// The tree-sitter [`LanguageFn`] for this grammar.
pub const LANGUAGE: LanguageFn = unsafe { LanguageFn::from_raw(tree_sitter_fish) };
