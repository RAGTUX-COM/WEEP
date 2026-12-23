//! The grammars of Go's module files for tree-sitter: `go.mod`, `go.sum`
//! and `go.work` (`Cargo.toml` says where each comes from).

use tree_sitter_language::LanguageFn;

extern "C" {
    fn tree_sitter_gomod() -> *const ();
    fn tree_sitter_gosum() -> *const ();
    fn tree_sitter_gowork() -> *const ();
}

/// `go.mod`'s grammar.
pub const LANGUAGE_GOMOD: LanguageFn = unsafe { LanguageFn::from_raw(tree_sitter_gomod) };
/// `go.sum`'s grammar.
pub const LANGUAGE_GOSUM: LanguageFn = unsafe { LanguageFn::from_raw(tree_sitter_gosum) };
/// `go.work`'s grammar.
pub const LANGUAGE_GOWORK: LanguageFn = unsafe { LanguageFn::from_raw(tree_sitter_gowork) };
