//! A language server client, free of gpui: what Fleet's Smart Mode is when
//! the IntelliJ backend is replaced by a server speaking the Language Server
//! Protocol (`docs/roadmap.md`, M7). The app owns one [`Client`] per server
//! (rust-analyzer first), feeds it the open documents and asks it for
//! completions, hovers, definitions, references, renames, formatting, code
//! actions and semantic tokens; the answers arrive through [`Client::poll`]
//! as [`Event`]s, like a run configuration's output does in `weep-run`.
//!
//! - `transport`: JSON-RPC 2.0 framed with `Content-Length` over the
//!   server's pipes, on two threads.
//! - `client`: the handshake, the request ids, the server's own requests
//!   (progress, configuration, `workspace/applyEdit`), shutdown.
//! - `position`: LSP positions (UTF-8, UTF-16 or UTF-32 columns, as the
//!   server negotiated) against WEEP's char offsets.
//! - `edits`: text edits and workspace edits as char-range replacements.
//! - `stale`: the versions sent, and whether an edit still fits a file.
//! - `sync`: the change `didChange` sends, a range where the server takes one.
//! - `snippet`: an LSP snippet as plain text with the first tabstop.
//! - `semantic`: semantic tokens decoded and mapped onto Fleet's
//!   `textAttributes` keys.
//! - `servers`: which server runs for which language, and where it is.
//! - `markup`: Markdown from hovers and documentation as plain lines.
//! - `lens`: code lenses as Fleet's code vision rows (runnables left out).
//! - `inlay`: inlay hints as labels at char offsets.
//! - `runnables`: rust-analyzer's runnables, the gutter's run icons.
//! - `related`: a diagnostic's details (code and link, the check's or the
//!   server's own, the compiler's rendered text, related spans as labels).
//! - `flycheck`: rust-analyzer's check on save (`cargo check` or clippy):
//!   run, cancel, clear, its settings, its progress as a status.
//! - `expand`: a macro call's recursive expansion.
//! - `hierarchy`: the call hierarchy (callers, callees, call sites) and the
//!   recursion mark.
//! - `impls`: the gutter's implemented and implementing marks, from the
//!   outline and goto requests.
//! - `editing`: rust-analyzer's join lines, move item, matching brace,
//!   on-enter and external documentation.
//! - `pull`: diagnostics a server gives only when asked (M11: ESLint's).
//! - `preview`: what a quick fix's edit changes, as Fleet's quick fixes
//!   preview lays it out (M10).
//! - `color`: the colours a server finds in a file (`textDocument/
//!   documentColor`), the editor's swatches (the web pack).
//! - `links`: a file's links (`textDocument/documentLink`) and where each
//!   leads.
//! - `relay`: Vue's server's requests to the TypeScript server, passed on
//!   by the client (the web pack's step 7).
//! - `several`: what several servers on one file answer to one request:
//!   the first in their order that takes it (`Turns`).
//! - `tags`: the completion items that can name a tag.
//! - `file_uri`: `file:` URIs and paths both ways, Unix's and Windows',
//!   and a server's URIs that lsp-types' `Uri` would refuse mended.
//! - `schemas`: a JSON schema the JSON server asks the client for:
//!   answered from WEEP's cache, fetched when a `weep.` key allows it, or
//!   refused.
//! - `projects`: the projects a server that finds none by itself is told
//!   to load (the C# and F# pack's rung 1: roslyn-ls').
//! - `documents`: documents a server hands out that are no files of the
//!   user's (decompiled types, generated sources), shown read-only.

pub mod checker;
pub mod clangd;
pub mod client;
pub mod color;
pub mod documents;
pub mod editing;
pub mod edits;
pub mod expand;
pub mod file_uri;
pub mod flycheck;
pub mod hierarchy;
pub mod impls;
pub mod inlay;
pub mod jdt;
pub mod lens;
pub mod links;
pub mod markup;
pub mod mdn;
pub mod position;
pub mod preview;
pub mod projects;
pub mod pull;
pub mod related;
pub mod relay;
pub mod runnables;
pub mod schemas;
pub mod semantic;
pub mod servers;
pub mod several;
pub mod snippet;
pub mod stale;
pub mod sync;
pub mod tags;
pub mod transport;

pub use client::{Client, Event, MessageLevel, RequestId, ResponseError};
pub use edits::{
    apply, changes, has_file_operations, position_of, rewrite_files, workspace_edit_files,
    FileEdits, Rewrite, TextChange,
};
pub use lsp_types;
pub use position::{column_from_lsp, column_to_lsp, Encoding};
pub use servers::{language_id, ServerCommand};

use std::path::{Path, PathBuf};

/// The `file:` URI of an absolute path (a relative one is made absolute
/// against the current directory, as a server would not know it), written
/// as `file_uri` writes it: a Windows drive's letter in lower case, as VS
/// Code writes it and rust-analyzer answers. `None` for a path that is no
/// UTF-8 or has no URI form.
pub fn uri(path: &Path) -> Option<lsp_types::Uri> {
    let absolute = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir().ok()?.join(path)
    };
    let text = file_uri::from_path(absolute.to_str()?, file_uri::Platform::HOST)?;
    text.parse().ok()
}

/// The path of a `file:` URI, in any spelling a server sends it; `None`
/// for any other scheme.
pub fn path(uri: &lsp_types::Uri) -> Option<PathBuf> {
    file_uri::to_path(uri.as_str(), file_uri::Platform::HOST).map(PathBuf::from)
}

#[cfg(test)]
mod live;

#[cfg(test)]
mod web;

#[cfg(test)]
mod web_markup;

// The Python pack's rung 1 against the real servers.
#[cfg(test)]
mod python;

// The C# and F# pack's rung 1 against the real servers.
#[cfg(test)]
mod csharp;

// The C# and F# pack's rung 1: FsAutoComplete against the real server.
#[cfg(test)]
mod fsharp;

// The Go pack's rung 1: gopls against the real server.
#[cfg(test)]
mod go;

// The shell pack's server: bash-language-server against the real server.
#[cfg(test)]
mod bash;

// The YAML pack's rung 1: yaml-language-server against the real server.
#[cfg(test)]
mod yaml;

// The Java and Kotlin pack's rung 1: JDT LS and the Kotlin server.
#[cfg(test)]
mod jvm;

// The web pack's step 7: the frameworks' servers, a module each.
#[cfg(test)]
mod frameworks;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uri_round_trip() {
        let dir = std::env::temp_dir()
            .join("weep-lsp uri test")
            .join("main.rs");
        let url = uri(&dir).expect("a file uri");
        assert!(url.as_str().starts_with("file://"));
        assert_eq!(path(&url).as_deref(), Some(dir.as_path()));
    }

    #[test]
    fn a_drive_letter_is_written_in_lower_case() {
        #[cfg(windows)]
        {
            let url = uri(Path::new(r"C:\Users\me\a.rs")).unwrap();
            assert_eq!(url.as_str(), "file:///c:/Users/me/a.rs");
            assert_eq!(path(&url).as_deref(), Some(Path::new(r"C:\Users\me\a.rs")));
        }
        // The rest is `file_uri`'s, tested there for both platforms.
    }
}
