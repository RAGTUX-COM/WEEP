//! Kotlin's grammar for tree-sitter: tree-sitter-kotlin-ng 1.1.0 with its parse
//! tables written compact (`Cargo.toml`, `compact.rs`).

use tree_sitter_language::LanguageFn;

extern "C" {
    fn tree_sitter_kotlin() -> *const ();
}

/// The tree-sitter [`LanguageFn`] for this grammar.
pub const LANGUAGE: LanguageFn = unsafe { LanguageFn::from_raw(tree_sitter_kotlin) };
