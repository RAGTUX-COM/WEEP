//! Markdown's source as an editor shows it (`docs/fleet-probe.md`,
//! "Markdown's source: colours and folds"). tree-sitter-md is two grammars:
//! the blocks (headings, lists, quotes, fences, HTML blocks) and the inlines
//! (emphasis, links, code spans, inline HTML) of each paragraph or heading.
//! The file's tree is the blocks'; each `inline` node is a layer of
//! [`Language::MarkdownInline`](crate::Language::MarkdownInline), a fenced
//! code block a layer of the language its info string names
//! ([`Language::from_fence`](crate::Language::from_fence)), the HTML blocks
//! one layer of HTML and a paragraph's inline tags another
//! ([`crate::layers`]).
//!
//! The colours are Fleet's keys, as Fleet 1.48 paints a Markdown editor
//! (seen on Linux): a heading's text `markup.heading`; the marks of
//! headings, lists, quotes and emphasis one colour (estimated `keyword`); a
//! quote's text, a code span's and an unknown fence's `markup.code.block`;
//! links `link`. Where the owner asked for more than Fleet shows (RustRover's
//! look, its behaviour only): a link's text and address in italics and
//! underlined (`link` with Fleet's `link.always.visible` and
//! `markup.italic`), its parentheses in a colour of their own
//! (`weep.markup.link.bracket`), `~~struck~~` struck
//! (`weep.markup.strikethrough`), a fence's code in its own language's
//! colours, HTML in HTML's.
//!
//! Emphasis nests (`***both***`, bold in a heading), so an inline's span
//! may carry several keys at once, joined by `+` (`markup.bold+
//! markup.italic`): the theme lays them over each other, the last key with
//! a colour giving the colour ([`compose`]).

use crate::source::{Pieces, Source};
use crate::Span;
use std::collections::HashSet;
use std::ops::Range;
use std::sync::{Mutex, OnceLock};
use tree_sitter::{Node, Tree};

/// A link's text, its brackets and its address: Fleet's `link` colour,
/// underlined as Fleet's `link.always.visible`, in italics.
pub(crate) const LINK: &str = "link+link.always.visible+markup.italic";
/// A link's parentheses and an autolink's angle brackets (WEEP's own key:
/// Fleet's themes have none for a link's punctuation).
pub(crate) const LINK_BRACKET: &str = "weep.markup.link.bracket";
/// `~~struck~~` (WEEP's own key: Fleet paints it grey and draws no line).
pub(crate) const STRIKE: &str = "weep.markup.strikethrough";
/// The marks of emphasis, of headings, lists and quotes (Fleet paints
/// them in one colour, its themes' `keyword` colour in Dark: an estimate
/// of the key).
pub(crate) const MARK: &str = "keyword";
/// A code span between its backticks (WEEP's own key: Fleet's themes paint
/// it as a code block; the editor washes its background as the JetBrains
/// IDEs do).
pub const CODE_SPAN: &str = "weep.markup.code.span";

/// The blocks' highlight query, WEEP's own on Fleet's keys (the grammar's
/// stock one, nvim-treesitter's, paints the marks as punctuation and a
/// heading's text only). Its capture names are `CAPTURES`' `markdown.*`.
pub(crate) const BLOCK_HIGHLIGHTS: &str = r#"
(fenced_code_block) @markdown.code
(indented_code_block) @markdown.code
(html_block) @markdown.code
(block_quote) @markdown.quote
(info_string) @markdown.info
(fenced_code_block_delimiter) @markdown.plain

(atx_heading (inline) @markdown.heading)
(setext_heading (paragraph) @markdown.heading)
[
  (atx_h1_marker)
  (atx_h2_marker)
  (atx_h3_marker)
  (atx_h4_marker)
  (atx_h5_marker)
  (atx_h6_marker)
  (setext_h1_underline)
  (setext_h2_underline)
  (list_marker_plus)
  (list_marker_minus)
  (list_marker_star)
  (list_marker_dot)
  (list_marker_parenthesis)
  (thematic_break)
  (block_quote_marker)
  (block_continuation)
  (task_list_marker_checked)
  (task_list_marker_unchecked)
] @markdown.mark

(pipe_table_header "|" @markdown.mark)
(pipe_table_row "|" @markdown.mark)
(pipe_table_delimiter_row) @markdown.mark

(link_reference_definition (link_label) @markdown.link)
(link_reference_definition (link_destination) @markdown.link)
(link_reference_definition (link_title) @markdown.title)

(backslash_escape) @markdown.escape
"#;

/// The blocks' injections, WEEP's own: a fence's code in the language its
/// info string names, the HTML blocks as one HTML text (a `<details>`
/// block and its `</details>` block with Markdown between are one element),
/// every `inline` node as the inline grammar. The blocks' grammar puts the punctuation inside these
/// nodes as anonymous children and a line's continuation (a quote's `>`, a
/// list item's indent) as a named one: only the named ones are left out.
pub(crate) const INJECTIONS: &str = r#"
((fenced_code_block
  (info_string (language) @injection.language)
  (code_fence_content) @injection.content)
 (#set! weep.named-children))

((html_block) @injection.content
 (#set! injection.language "html")
 (#set! injection.combined)
 (#set! weep.named-children))

; Front matter, its `---` lines too: they are YAML's own.
((minus_metadata) @injection.content
 (#set! injection.language "yaml"))

((inline) @injection.content
 (#set! injection.language "markdown_inline")
 (#set! weep.named-children))

((pipe_table_cell) @injection.content
 (#set! injection.language "markdown_inline")
 (#set! weep.named-children))
"#;

/// The inlines' injections: a paragraph's inline HTML tags (`<kbd>`,
/// `</kbd>`, `<img …>`) as one HTML text.
pub(crate) const INLINE_INJECTIONS: &str = r#"
((html_tag) @injection.content
 (#set! injection.language "html")
 (#set! injection.combined)
 (#set! weep.named-children))
"#;

/// The inlines' highlight query: what tree-sitter-highlight paints of an
/// inline layer (`Highlighter::highlight_reference`), one key a span. The
/// editor's spans are [`inline_spans`]', which nest.
pub(crate) const INLINE_HIGHLIGHTS: &str = r#"
(code_span) @markdown.code
(emphasis_delimiter) @markdown.mark
(emphasis) @markdown.italic
(strong_emphasis) @markdown.bold
(strikethrough) @markdown.strike
[(link_destination) (uri_autolink) (email_autolink) (link_text) (image_description) (link_label)] @markdown.link
(link_title) @markdown.title
[(backslash_escape) (hard_line_break)] @markdown.escape
[(entity_reference) (numeric_character_reference)] @markdown.entity
"#;

/// `keys` joined by `+`, each once, as one `&'static str` (a span's
/// attribute is one): the same keys give the same string, kept for the
/// process (there are a few dozen such mixes).
pub(crate) fn compose(keys: &[&str]) -> &'static str {
    let mut parts: Vec<&str> = Vec::new();
    for key in keys {
        for part in key.split('+') {
            if !part.is_empty() && !parts.contains(&part) {
                parts.push(part);
            }
        }
    }
    let joined = parts.join("+");
    static KEYS: OnceLock<Mutex<HashSet<&'static str>>> = OnceLock::new();
    let mut keys = KEYS
        .get_or_init(Default::default)
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    if let Some(&key) = keys.get(joined.as_str()) {
        return key;
    }
    let key: &'static str = Box::leak(joined.into_boxed_str());
    keys.insert(key);
    key
}

/// The spans of an inline layer's `tree` over `range` of `source`, cut to
/// it, in order: each piece of text with the keys of every node round it.
pub(crate) fn inline_spans<S: Source + ?Sized>(
    tree: &Tree,
    source: &S,
    range: Range<usize>,
) -> Vec<Span> {
    let mut out = Vec::new();
    let root = tree.root_node();
    paint(root, &mut Vec::new(), source, &range, &mut out);
    out.retain(|s| s.range.start < s.range.end);
    out
}

/// What an inline link's or an image's parentheses hold (the address and a
/// title), in bytes, for each in an inline tree: `[text](this)`.
pub(crate) fn link_addresses_in(tree: &Tree, out: &mut Vec<Range<usize>>) {
    let mut cursor = tree.walk();
    loop {
        let node = cursor.node();
        if matches!(node.kind(), "inline_link" | "image") {
            let mut inner = node.walk();
            let children: Vec<Node> = node.children(&mut inner).collect();
            let open = children.iter().rev().find(|n| n.kind() == "(");
            let close = children.last().filter(|n| n.kind() == ")");
            if let (Some(open), Some(close)) = (open, close) {
                if open.end_byte() < close.start_byte() {
                    out.push(open.end_byte()..close.start_byte());
                }
            }
        }
        if cursor.goto_first_child() {
            continue;
        }
        while !cursor.goto_next_sibling() {
            if !cursor.goto_parent() {
                return;
            }
        }
    }
}

/// What a node adds to the keys of the nodes round it.
fn own_key(node: Node<'_>) -> Option<&'static str> {
    let parent = node.parent().map(|p| p.kind()).unwrap_or_default();
    let in_link = matches!(
        parent,
        "inline_link"
            | "image"
            | "full_reference_link"
            | "collapsed_reference_link"
            | "shortcut_link"
    );
    Some(match node.kind() {
        "emphasis" => "markup.italic",
        "strong_emphasis" => "markup.bold",
        "strikethrough" => STRIKE,
        "emphasis_delimiter" => MARK,
        "code_span" => CODE_SPAN,
        // A code span's backticks in the text's colour, as Fleet.
        "code_span_delimiter" => "punctuation",
        "link_text" | "image_description" | "link_destination" | "link_label" => LINK,
        "link_title" => "string",
        "(" | ")" if in_link => LINK_BRACKET,
        "[" | "]" | "!" if in_link => LINK,
        "backslash_escape" | "hard_line_break" => "string.escape",
        "entity_reference" | "numeric_character_reference" => "entityReference.html",
        _ => return None,
    })
}

fn paint<S: Source + ?Sized>(
    node: Node<'_>,
    keys: &mut Vec<&'static str>,
    source: &S,
    range: &Range<usize>,
    out: &mut Vec<Span>,
) {
    let span = node.byte_range();
    if span.end <= range.start || span.start >= range.end {
        // Out of view; an empty node paints nothing either.
        if !(span.is_empty() && range.contains(&span.start)) {
            return;
        }
    }
    let pushed = own_key(node).map(|k| keys.push(k)).is_some();
    let emit = |from: usize, to: usize, keys: &[&'static str], out: &mut Vec<Span>| {
        let (from, to) = (from.max(range.start), to.min(range.end));
        if from < to && !keys.is_empty() {
            out.push(Span {
                range: from..to,
                attribute: compose(keys),
            });
        }
    };
    match node.kind() {
        // An inline HTML tag is HTML's layer; a formula is nobody's.
        "html_tag" | "latex_block" => {}
        // `<https://…>`: the address as a link's, its brackets as a link's
        // parentheses.
        "uri_autolink" | "email_autolink" if span.len() >= 2 => {
            emit(span.start, span.start + 1, &with(keys, LINK_BRACKET), out);
            emit(span.start + 1, span.end - 1, &with(keys, LINK), out);
            emit(span.end - 1, span.end, &with(keys, LINK_BRACKET), out);
        }
        _ => {
            let mut at = span.start;
            let mut cursor = node.walk();
            let root = node.parent().is_none();
            // The inline's own punctuation tokens (a `:` of an address
            // in its text) are no nodes of its: its text runs between its
            // named children.
            for child in node.children(&mut cursor).filter(|c| !root || c.is_named()) {
                if child.start_byte() > at {
                    gap(
                        at,
                        child.start_byte(),
                        keys,
                        root,
                        source,
                        range,
                        out,
                        &emit,
                    );
                }
                paint(child, keys, source, range, out);
                at = at.max(child.end_byte());
            }
            if at < span.end {
                gap(at, span.end, keys, root, source, range, out, &emit);
            }
        }
    }
    if pushed {
        keys.pop();
    }
}

fn with(keys: &[&'static str], key: &'static str) -> Vec<&'static str> {
    let mut keys = keys.to_vec();
    keys.push(key);
    keys
}

/// Text between a node's children: in the node's keys, and in the inline's
/// own text (no node round it) a bare address (GFM's autolink extension,
/// which the grammar does not parse) as a link.
#[allow(clippy::too_many_arguments)]
fn gap<S: Source + ?Sized>(
    from: usize,
    to: usize,
    keys: &[&'static str],
    root: bool,
    source: &S,
    range: &Range<usize>,
    out: &mut Vec<Span>,
    emit: &impl Fn(usize, usize, &[&'static str], &mut Vec<Span>),
) {
    if !root || to <= range.start || from >= range.end {
        emit(from, to, keys, out);
        return;
    }
    let bytes: Vec<u8> = Pieces::new(source, from..to).flatten().copied().collect();
    let mut at = 0;
    for url in bare_urls(&bytes) {
        emit(from + at, from + url.start, keys, out);
        emit(from + url.start, from + url.end, &with(keys, LINK), out);
        at = url.end;
    }
    emit(from + at, to, keys, out);
}

/// The bare addresses in `text` (GFM's extended autolinks: `http://`,
/// `https://` and `www.` at a word's start), as GitHub ends them: at white
/// space or `<`, less trailing punctuation and an unmatched `)`.
pub(crate) fn bare_urls(text: &[u8]) -> Vec<Range<usize>> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < text.len() {
        let rest = &text[i..];
        let prefix = [&b"https://"[..], b"http://", b"www."]
            .iter()
            .find(|p| rest.len() > p.len() && rest[..p.len()].eq_ignore_ascii_case(p))
            .map_or(0, |p| p.len());
        let starts = prefix > 0;
        let at_word = i == 0 || !(text[i - 1].is_ascii_alphanumeric() || text[i - 1] == b'/');
        if !(starts && at_word) {
            i += 1;
            continue;
        }
        let mut end = i;
        while end < text.len() && !text[end].is_ascii_whitespace() && text[end] != b'<' {
            end += 1;
        }
        // Trailing punctuation is the sentence's; a `)` only when the
        // address opened none to match it.
        while let Some(&last) = text[i..end].last() {
            let opened = text[i..end].iter().filter(|&&b| b == b'(').count();
            let closed = text[i..end].iter().filter(|&&b| b == b')').count();
            let trailing = matches!(
                last,
                b'?' | b'!' | b'.' | b',' | b':' | b'*' | b'_' | b'~' | b'\'' | b'"' | b';'
            );
            if !(trailing || (last == b')' && closed > opened)) {
                break;
            }
            end -= 1;
        }
        // Something after the scheme or `www.`.
        if end > i + prefix {
            out.push(i..end);
        }
        i = end.max(i + 1);
    }
    out
}

/// `base` (a host's spans) with an inline layer's spans laid in: where both
/// have a span, one span with the keys of both (a heading's colour with a
/// link's or bold's), else either's. Both sorted and without overlaps, as
/// the result is.
pub(crate) fn merge(base: Vec<Span>, over: Vec<Span>) -> Vec<Span> {
    if over.is_empty() {
        return base;
    }
    let mut cuts: Vec<usize> = Vec::with_capacity(2 * (base.len() + over.len()));
    for s in base.iter().chain(&over) {
        cuts.push(s.range.start);
        cuts.push(s.range.end);
    }
    cuts.sort_unstable();
    cuts.dedup();
    let key_at = |spans: &[Span], from: usize| -> Option<&'static str> {
        let i = spans.partition_point(|s| s.range.end <= from);
        spans
            .get(i)
            .filter(|s| s.range.start <= from)
            .map(|s| s.attribute)
    };
    let mut out: Vec<Span> = Vec::new();
    for pair in cuts.windows(2) {
        let (from, to) = (pair[0], pair[1]);
        let attribute = match (key_at(&base, from), key_at(&over, from)) {
            (Some(b), Some(o)) => compose(&[b, o]),
            (Some(k), None) | (None, Some(k)) => k,
            (None, None) => continue,
        };
        match out.last_mut() {
            Some(last) if last.range.end == from && last.attribute == attribute => {
                last.range.end = to
            }
            _ => out.push(Span {
                range: from..to,
                attribute,
            }),
        }
    }
    out
}

/// `spans` less what lies inside `ranges` (a fence's code, an HTML block:
/// their own grammar's colours, and their plain text the editor's, not the
/// code block's colour round them).
pub(crate) fn cut(spans: Vec<Span>, ranges: &[Range<usize>]) -> Vec<Span> {
    if ranges.is_empty() {
        return spans;
    }
    let mut out = Vec::with_capacity(spans.len());
    for span in spans {
        let mut pieces = vec![span.range.clone()];
        for r in ranges {
            if r.end <= span.range.start || r.start >= span.range.end {
                continue;
            }
            pieces = pieces
                .into_iter()
                .flat_map(|p| {
                    [p.start..r.start.min(p.end), r.end.max(p.start)..p.end]
                        .into_iter()
                        .filter(|q| q.start < q.end)
                })
                .collect();
        }
        out.extend(pieces.into_iter().map(|range| Span {
            range,
            attribute: span.attribute,
        }));
    }
    out
}

/// A heading's level: an ATX heading's by its marker, a setext heading's
/// by its underline (`=` 1, `-` 2).
fn heading_level(heading: Node<'_>) -> Option<usize> {
    let mut cursor = heading.walk();
    let level = heading.named_children(&mut cursor).find_map(|c| {
        Some(match c.kind() {
            "atx_h1_marker" | "setext_h1_underline" => 1,
            "atx_h2_marker" | "setext_h2_underline" => 2,
            "atx_h3_marker" => 3,
            "atx_h4_marker" => 4,
            "atx_h5_marker" => 5,
            "atx_h6_marker" => 6,
            _ => return None,
        })
    });
    level
}

/// The headings of the document's own blocks (not those in a list or a
/// quote), in order, with their levels.
fn headings<'t>(node: Node<'t>, out: &mut Vec<(Node<'t>, usize)>) {
    let mut cursor = node.walk();
    for child in node.named_children(&mut cursor) {
        match child.kind() {
            "atx_heading" | "setext_heading" => {
                if let Some(level) = heading_level(child) {
                    out.push((child, level));
                }
            }
            "section" | "document" => headings(child, out),
            _ => {}
        }
    }
}

/// A heading's section: from the end of the heading's first line to the
/// end of the last line before the next heading of its level or a higher
/// one (else the text's end), trailing blank lines left out. Setext
/// headings too, which the grammar's `section` nodes do not end at.
pub(crate) fn section_folds(tree: &Tree, text: &str) -> Vec<crate::Fold> {
    let mut found = Vec::new();
    headings(tree.root_node(), &mut found);
    let mut out = Vec::new();
    for (i, (heading, level)) in found.iter().enumerate() {
        let start = heading.start_byte();
        let end = found[i + 1..]
            .iter()
            .find(|(_, l)| l <= level)
            .map_or(text.len(), |(next, _)| next.start_byte());
        let Some(body) = text.get(start..end) else {
            continue;
        };
        let Some(first_line_end) = body.find('\n').map(|n| start + n) else {
            continue;
        };
        let trimmed_end = start + body.trim_end().len();
        if trimmed_end <= first_line_end {
            continue;
        }
        let start_row = heading.start_position().row;
        let end_row = start_row + text[start..trimmed_end].matches('\n').count();
        out.push(crate::Fold {
            start_row,
            end_row,
            inner: first_line_end..trimmed_end,
            ends: start..trimmed_end,
            dashed: false,
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn urls(text: &str) -> Vec<&str> {
        bare_urls(text.as_bytes())
            .into_iter()
            .map(|r| &text[r])
            .collect()
    }

    #[test]
    fn bare_addresses_end_as_githubs_do() {
        assert_eq!(
            urls("see https://example.com/path. and (www.weep.cc) or http://a.b/c_(d)!"),
            [
                "https://example.com/path",
                "www.weep.cc",
                "http://a.b/c_(d)"
            ]
        );
        assert_eq!(urls("nohttps://x.y https:// www."), Vec::<&str>::new());
        assert_eq!(urls("a,https://x.y,"), ["https://x.y"]);
    }

    #[test]
    fn keys_compose_once() {
        let a = compose(&["markup.bold", "markup.italic"]);
        assert_eq!(a, "markup.bold+markup.italic");
        assert!(std::ptr::eq(a, compose(&["markup.bold+markup.italic"])));
        assert_eq!(compose(&[LINK, "markup.italic"]), LINK);
    }

    fn span(range: Range<usize>, attribute: &'static str) -> Span {
        Span { range, attribute }
    }

    #[test]
    fn an_inlines_spans_join_the_hosts() {
        let base = vec![span(0..10, "markup.heading")];
        let over = vec![span(2..4, "markup.bold"), span(8..12, "link")];
        assert_eq!(
            merge(base, over),
            [
                span(0..2, "markup.heading"),
                span(2..4, compose(&["markup.heading", "markup.bold"])),
                span(4..8, "markup.heading"),
                span(8..10, compose(&["markup.heading", "link"])),
                span(10..12, "link"),
            ]
        );
    }

    #[test]
    fn a_layers_ranges_cut_the_hosts_spans() {
        let spans = vec![span(0..10, "a"), span(12..20, "b")];
        assert_eq!(
            cut(spans, &[2..4, 6..14]),
            [span(0..2, "a"), span(4..6, "a"), span(14..20, "b")]
        );
    }
}
