//! clangd's extensions to the protocol that WEEP asks for (C and C++,
//! `docs/c-cpp.md`), checked against clangd 21:
//!
//! - `textDocument/switchSourceHeader`: the header of a source file, or
//!   the source of a header, as a URI, `null` where clangd finds none. Not
//!   in the server's capabilities: asked of the file's server as it is.
//! - Inactive regions need no request: a client that does not declare
//!   `inactiveRegionsCapabilities` (WEEP declares none) gets the lines a
//!   preprocessor condition leaves out as semantic tokens of the type
//!   `comment`, drawn in the comment's colour (`semantic`).

use lsp_types::request::Request;
use lsp_types::{TextDocumentIdentifier, Uri};

/// `textDocument/switchSourceHeader`.
pub enum SwitchSourceHeader {}

impl Request for SwitchSourceHeader {
    type Params = TextDocumentIdentifier;
    type Result = Option<Uri>;
    const METHOD: &'static str = "textDocument/switchSourceHeader";
}

/// The answer's file, if it names one.
pub fn counterpart(answer: &serde_json::Value) -> Option<std::path::PathBuf> {
    let text = answer.as_str()?;
    crate::file_uri::to_path(text, crate::file_uri::Platform::HOST).map(std::path::PathBuf::from)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_answer_is_a_file_or_none() {
        let uri = if cfg!(windows) {
            "file:///C:/w/src/a.h"
        } else {
            "file:///w/src/a.h"
        };
        let answer = serde_json::json!(uri);
        let path = counterpart(&answer).unwrap();
        assert!(path.ends_with("a.h"), "{}", path.display());
        assert_eq!(counterpart(&serde_json::Value::Null), None);
        assert_eq!(counterpart(&serde_json::json!("not a uri")), None);
    }
}
