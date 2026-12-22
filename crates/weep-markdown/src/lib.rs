//! Markdown for WEEP's preview, kept free of gpui so it can be tested on its
//! own.
//!
//! - [`blocks`]: a document parsed into blocks (headings, paragraphs, lists,
//!   quotes, code, tables, rules, HTML) with styled inline text, each block
//!   carrying the source lines it came from, so the preview can follow the
//!   editor line by line. Parsed by `pulldown-cmark`: CommonMark with GFM's
//!   tables, task lists and strikethrough.
//! - [`html`]: the HTML a README writes (centred logos, badges, `<details>`)
//!   read into the same blocks by a small tolerant tokenizer; tags never
//!   show as text.
//! - [`svg`]: whether an SVG names files outside itself, and its size.
//! - [`edit`]: Fleet's `markdown/*` actions (toggle bold, italic and
//!   strikethrough, create code and link) as plain edits on the text, as
//!   Fleet 1.48 makes them.
//! - [`table`]: a GFM table at a caret, its rows and cells, and the edits
//!   on it (cell navigation, rows and columns, alignment, formatting) as
//!   RustRover makes them.
//! - [`select`]: the preview's text selection: places in its painted text,
//!   words, and the plain text a selection copies.

pub mod blocks;
pub mod edit;
pub mod html;
pub mod select;
pub mod svg;
pub mod table;

pub use blocks::{
    changed_blocks, parse, slug, Align, Block, Image, Inline, Item, Kind, Markdown, Run, Style,
    Text,
};
pub use edit::{
    create_code, create_link, for_each, heading_level, set_heading, toggle_italic, toggle_list,
    toggle_wrap, Edit, ListKind,
};
pub use html::Dim;
