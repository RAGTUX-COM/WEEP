//! F#'s grammars for tree-sitter: tree-sitter-fsharp 0.3.13 with their parse
//! tables written compact (`Cargo.toml`, `compact.rs`).

use tree_sitter_language::LanguageFn;

extern "C" {
    fn tree_sitter_fsharp() -> *const ();
    fn tree_sitter_fsharp_signature() -> *const ();
}

/// The tree-sitter [`LanguageFn`] for F#'s source files and scripts.
pub const LANGUAGE_FSHARP: LanguageFn = unsafe { LanguageFn::from_raw(tree_sitter_fsharp) };

/// The tree-sitter [`LanguageFn`] for F#'s signature files (`.fsi`).
pub const LANGUAGE_SIGNATURE: LanguageFn =
    unsafe { LanguageFn::from_raw(tree_sitter_fsharp_signature) };
