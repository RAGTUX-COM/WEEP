//! HTTP request files (`.http`, `.rest`: the format of the JetBrains IDEs'
//! HTTP client) for [tree-sitter](https://tree-sitter.github.io/): a tree
//! for highlighting, folding and listing a file's requests. It is tolerant:
//! a request still being typed parses without an error, and nothing that
//! sends a request reads this tree.
//!
//! ```
//! let code = "### List\nGET https://example.com/items\nAccept: application/json\n";
//! let mut parser = tree_sitter::Parser::new();
//! parser
//!     .set_language(&tree_sitter_http_request::LANGUAGE.into())
//!     .unwrap();
//! let tree = parser.parse(code, None).unwrap();
//! assert!(!tree.root_node().has_error());
//! ```

use tree_sitter_language::LanguageFn;

extern "C" {
    fn tree_sitter_http() -> *const ();
}

/// The grammar.
pub const LANGUAGE: LanguageFn = unsafe { LanguageFn::from_raw(tree_sitter_http) };

/// The content of the [`node-types.json`] file for this grammar.
///
/// [`node-types.json`]: https://tree-sitter.github.io/tree-sitter/using-parsers/6-static-node-types
pub const NODE_TYPES: &str = include_str!("../../src/node-types.json");

/// The highlight query, on tree-sitter's conventional capture names.
pub const HIGHLIGHTS_QUERY: &str = include_str!("../../queries/highlights.scm");

#[cfg(test)]
mod tests {
    #[test]
    fn the_grammar_loads_and_its_query_compiles() {
        let language = super::LANGUAGE.into();
        let mut parser = tree_sitter::Parser::new();
        parser.set_language(&language).expect("the grammar loads");
        tree_sitter::Query::new(&language, super::HIGHLIGHTS_QUERY).expect("the query compiles");
    }
}
