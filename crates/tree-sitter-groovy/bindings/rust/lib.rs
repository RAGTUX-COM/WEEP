//! Groovy's grammar for tree-sitter: murtaza64/tree-sitter-groovy at 2a6ddd5 with its parse
//! tables written compact (`Cargo.toml`, `compact.rs`).

use tree_sitter_language::LanguageFn;

extern "C" {
    fn tree_sitter_groovy() -> *const ();
}

/// The tree-sitter [`LanguageFn`] for this grammar.
pub const LANGUAGE: LanguageFn = unsafe { LanguageFn::from_raw(tree_sitter_groovy) };
