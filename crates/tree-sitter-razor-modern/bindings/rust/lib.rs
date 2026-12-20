//! Razor's grammar for tree-sitter (`.razor`, `.cshtml`):
//! tree-sitter-razor-modern 1.2.1 with its parse tables written compact
//! (`Cargo.toml`, `compact.rs`).

use tree_sitter_language::LanguageFn;

extern "C" {
    fn tree_sitter_razor() -> *const ();
}

/// The tree-sitter [`LanguageFn`] for this grammar.
pub const LANGUAGE: LanguageFn = unsafe { LanguageFn::from_raw(tree_sitter_razor) };
