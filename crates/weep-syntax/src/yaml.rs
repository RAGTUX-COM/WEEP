//! YAML (`docs/yaml.md`), on tree-sitter-yaml: its colours on Fleet's own
//! YAML keys, a file's keys as its symbols, what folds, and where Enter
//! puts the caret. Every form here was seen in Fleet 1.48 unless said
//! otherwise (`docs/fleet-probe.md`, "YAML: the colours of a file").
//!
//! None of it asks which language row a file is of, only its grammar: a
//! row of another pack with `grammar = "yaml"` (the Compose files') gets
//! all of it.

use crate::indent::Step;
use crate::structure::line_region_fold;
use crate::symbols::{symbol, Crumb, Shows, Symbol, SymbolKind};
use crate::Fold;
use tree_sitter::Node;

/// YAML's colours as Fleet 1.48 paints them. Fleet does not tell a value
/// by its type: a plain or single-quoted scalar is `value.yaml` whatever it
/// holds (`42`, `true`, `null`, a date), and only a double-quoted one is a
/// string with escapes. A literal block (`|`) is the text's colour, its
/// header too, a folded one (`>`) a value.
pub(crate) const HIGHLIGHTS: &str = r#"
(comment) @comment

[(plain_scalar) (single_quote_scalar)] @yaml.value
(double_quote_scalar) @string
(escape_sequence) @escape
((block_scalar) @yaml.value
 (#match? @yaml.value "^>"))

(block_mapping_pair
  key: (flow_node
    [(plain_scalar) (single_quote_scalar) (double_quote_scalar)] @yaml.key))
(flow_pair
  key: (flow_node
    [(plain_scalar) (single_quote_scalar) (double_quote_scalar)] @yaml.key))
; A complex key (`? key`) is a value's colour.
(block_mapping_pair
  "?"
  key: (flow_node
    [(plain_scalar) (single_quote_scalar)] @yaml.value))
((block_mapping_pair
  key: (flow_node (plain_scalar) @yaml.merge))
 (#eq? @yaml.merge "<<"))

(anchor_name) @yaml.anchor
(alias_name) @yaml.alias
(tag) @yaml.tag
[(yaml_directive) (tag_directive) (reserved_directive)] @yaml.value

["," "-" ":" "?" "[" "]" "{" "}" "*" "&" "---" "..."] @punctuation
"#;

/// The node a pair's value or a list's item holds, past its anchor, its
/// tag and the comments: a `block_mapping`, a `flow_sequence`, a scalar.
fn content(value: Node<'_>) -> Option<Node<'_>> {
    let mut cursor = value.walk();
    let found = value
        .named_children(&mut cursor)
        .filter(|c| !matches!(c.kind(), "anchor" | "tag" | "comment"))
        .last();
    found
}

/// How deep Goto's symbol search and the other readers of names go: a
/// file's keys three deep, none inside a list (JSON's rule). The Symbols
/// tool lists every key.
const SEARCHED_DEPTH: usize = 3;

/// A file's keys, nested, as Fleet's Symbols tool lists them: a key
/// holding a mapping `{}`, one holding a list `[ ]`, any other `p`; a
/// list's scalars by their text, the keys of a mapping in a list directly
/// under the list's key. The documents of a file follow each other in one
/// list.
pub(crate) fn walk(root: Node<'_>, text: &str, out: &mut Vec<Symbol>) {
    let mut cursor = root.walk();
    for document in root.named_children(&mut cursor) {
        if document.kind() != "document" {
            continue;
        }
        let mut inner = document.walk();
        for node in document.named_children(&mut inner) {
            if matches!(node.kind(), "block_node" | "flow_node") {
                rows(node, text, 0, true, out);
            }
        }
    }
}

/// The rows of a value's `node` (a `block_node` or `flow_node`) at
/// `depth`; `searched` while no list is round it.
fn rows(node: Node<'_>, text: &str, depth: usize, searched: bool, out: &mut Vec<Symbol>) {
    let Some(holder) = content(node) else {
        return;
    };
    let mut cursor = holder.walk();
    match holder.kind() {
        "block_mapping" | "flow_mapping" => {
            for pair in holder.named_children(&mut cursor) {
                if matches!(pair.kind(), "block_mapping_pair" | "flow_pair") {
                    key_row(pair, text, depth, searched, out);
                }
            }
        }
        "block_sequence" | "flow_sequence" => {
            for item in holder.named_children(&mut cursor) {
                let value = match item.kind() {
                    "block_sequence_item" => {
                        let mut inner = item.walk();
                        let value = item
                            .named_children(&mut inner)
                            .find(|c| matches!(c.kind(), "block_node" | "flow_node"));
                        value
                    }
                    "flow_node" => Some(item),
                    // `[a: 1]`: a mapping of one pair.
                    "flow_pair" => {
                        key_row(item, text, depth, false, out);
                        None
                    }
                    _ => None,
                };
                let Some(value) = value else { continue };
                match content(value) {
                    Some(c) if is_collection(c) => rows(value, text, depth, false, out),
                    Some(c) => {
                        let name = first_line(c, text);
                        if !name.is_empty() {
                            let mut row = symbol(c, name, None, SymbolKind::Key, c, depth, None);
                            row.shows = Shows::TOOL;
                            out.push(row);
                        }
                    }
                    None => {}
                }
            }
        }
        _ => {}
    }
}

fn is_collection(node: Node<'_>) -> bool {
    matches!(
        node.kind(),
        "block_mapping" | "flow_mapping" | "block_sequence" | "flow_sequence"
    )
}

fn key_row(pair: Node<'_>, text: &str, depth: usize, searched: bool, out: &mut Vec<Symbol>) {
    let value = pair.child_by_field_name("value");
    let holds = value.and_then(content);
    let kind = match holds.map(|h| h.kind()) {
        Some("block_mapping" | "flow_mapping") => SymbolKind::Object,
        Some("block_sequence" | "flow_sequence") => SymbolKind::Array,
        _ => SymbolKind::Key,
    };
    if let Some(key) = pair.child_by_field_name("key") {
        let written = first_line(key, text);
        let name = unquoted(&written).to_string();
        if !name.is_empty() {
            let mut row = symbol(key, name, Some(written.clone()), kind, pair, depth, None);
            if !searched || depth >= SEARCHED_DEPTH {
                row.shows = Shows::TOOL;
            }
            row.crumb = Crumb::Text(written);
            out.push(row);
        }
    }
    if let Some(value) = value {
        if holds.is_some_and(is_collection) {
            rows(value, text, depth + 1, searched, out);
        }
    }
}

fn unquoted(key: &str) -> &str {
    for quote in ['"', '\''] {
        if let Some(inner) = key.strip_prefix(quote).and_then(|k| k.strip_suffix(quote)) {
            return inner;
        }
    }
    key
}

/// A node's text up to its first line's end.
fn first_line(node: Node<'_>, text: &str) -> String {
    let all = text.get(node.byte_range()).unwrap_or("");
    all.lines().next().unwrap_or("").trim_end().to_string()
}

/// A pair, a list's item and a `---` document over several lines, each
/// from the end of its first line to its last line of text. One fold a
/// row: what starts on a list item's row is the item's, and a pair whose
/// value is a `[…]` or `{…}` opened on its row leaves the row to the
/// brackets. (The item's fold is WEEP's: Fleet has none on an item's row.)
pub(crate) fn fold(node: Node<'_>, text: &str) -> Option<Fold> {
    let row = node.start_position().row;
    match node.kind() {
        "document" => text
            .get(node.byte_range())?
            .starts_with("---")
            .then(|| line_region_fold(node, text))
            .flatten(),
        "block_sequence_item" => (!in_an_item_of(node, row))
            .then(|| line_region_fold(node, text))
            .flatten(),
        "block_mapping_pair" => {
            if in_an_item_of(node, row) {
                return None;
            }
            let bracket = node
                .child_by_field_name("value")
                .and_then(content)
                .is_some_and(|c| {
                    matches!(c.kind(), "flow_mapping" | "flow_sequence")
                        && c.start_position().row == row
                });
            (!bracket).then(|| line_region_fold(node, text)).flatten()
        }
        _ => None,
    }
}

/// Whether a list's item round `node` starts on `row` too.
fn in_an_item_of(node: Node<'_>, row: usize) -> bool {
    let mut at = node.parent();
    while let Some(parent) = at.filter(|p| p.start_position().row == row) {
        if parent.kind() == "block_sequence_item" {
            return true;
        }
        at = parent.parent();
    }
    false
}

/// Whether a file with errors is a template that makes YAML (Helm's
/// `{{ … }}` outside a string): its errors are the template's, not the
/// author's. GitHub's `${{ … }}` is plain text to YAML and no such sign.
/// Told from the tokens, two `{` side by side; Jinja's `{% … %}` stops
/// the grammar at its `{`, as an unclosed mapping does, and is an error.
pub(crate) fn is_template(root: Node<'_>) -> bool {
    let mut cursor = root.walk();
    let mut brace = None;
    loop {
        let node = cursor.node();
        if node.child_count() == 0 && !node.is_missing() {
            if brace == Some(node.start_byte()) && node.kind() == "{" {
                return true;
            }
            brace = (node.kind() == "{").then(|| node.end_byte());
        }
        if cursor.goto_first_child() {
            continue;
        }
        while !cursor.goto_next_sibling() {
            if !cursor.goto_parent() {
                return false;
            }
        }
    }
}

/// Whether a fold's head is a document's `---`, which Fleet keeps out of
/// the sticky lines.
pub fn is_document_start(line: &str) -> bool {
    line.strip_prefix("---")
        .is_some_and(|rest| rest.is_empty() || rest.starts_with([' ', '\t']))
}

/// Where Enter goes after `line` (the text before the caret):
///
/// - after `key:` with nothing behind it (an anchor, a tag and a comment
///   aside) and after a block scalar's `|` or `>`, one level in;
/// - after a list's `- key: value`, under the key (seen in Fleet);
/// - after a list's `- value`, the next item: the `- ` is written (seen in
///   Fleet); after a bare `-`, at the dash's column (seen too).
///
/// Fleet itself stays under `key:` where nothing follows it; a level in is
/// what the IDEs and VS Code do (an estimate). Read off the one line: a
/// line of a literal block's script is taken for YAML too.
pub(crate) fn step_after(line: &str) -> Step {
    let line = &line[..code_end(line)];
    let body = line.trim_start();
    let indent = line.len() - body.len();
    let mut rest = body;
    // The columns of the dashes before the content, and before the last.
    let (mut hang, mut last) = (0, 0);
    while let Some(after) = rest.strip_prefix('-') {
        if !(after.is_empty() || after.starts_with(' ')) {
            break;
        }
        last = hang;
        rest = after.trim_start_matches(' ');
        hang = line.len() - indent - rest.len();
    }
    let rest = rest.trim_end();
    if rest.is_empty() {
        return Step::Same;
    }
    let under = |deeper: bool| match (hang, deeper) {
        (0, false) => Step::Same,
        (0, true) => Step::Deeper,
        (columns, deeper) => Step::Under {
            columns,
            deeper,
            text: "",
        },
    };
    match key_colon(rest) {
        Some(colon) => under(opens(&rest[colon + 1..])),
        None if hang == 0 => Step::Same,
        None if opens(rest) => under(false),
        // An open quote or bracket goes on below.
        None if unfinished(rest) => under(false),
        None => Step::Under {
            columns: last,
            deeper: false,
            text: "- ",
        },
    }
}

/// Where the line's comment starts, else its end: a `#` at the start or
/// after white space, outside quotes.
fn code_end(line: &str) -> usize {
    let mut quotes = Quotes::default();
    let mut before = ' ';
    for (i, c) in line.char_indices() {
        if quotes.outside() && c == '#' && (before == ' ' || before == '\t') {
            return i;
        }
        quotes.read(before, c);
        before = c;
    }
    line.len()
}

/// Whether a value leaves its content to the lines below: nothing but
/// anchors, tags and a block scalar's header.
fn opens(value: &str) -> bool {
    value.split_whitespace().all(|word| {
        word.starts_with(['&', '!'])
            || word.strip_prefix(['|', '>']).is_some_and(|header| {
                header
                    .chars()
                    .all(|c| c.is_ascii_digit() || matches!(c, '+' | '-'))
            })
    })
}

/// The `:` that ends the line's key: outside quotes and brackets, before
/// white space or the line's end.
fn key_colon(text: &str) -> Option<usize> {
    let mut quotes = Quotes::default();
    let mut depth = 0usize;
    let mut before = ' ';
    let mut chars = text.char_indices().peekable();
    while let Some((i, c)) = chars.next() {
        if quotes.outside() {
            match c {
                // A plain scalar may hold brackets (`a[0]: 1`).
                '[' | '{' if depth > 0 || i == 0 => depth += 1,
                ']' | '}' => depth = depth.saturating_sub(1),
                ':' if depth == 0 && chars.peek().is_none_or(|(_, n)| n.is_whitespace()) => {
                    return Some(i)
                }
                _ => {}
            }
        }
        quotes.read(before, c);
        before = c;
    }
    None
}

fn unfinished(text: &str) -> bool {
    let mut quotes = Quotes::default();
    let mut before = ' ';
    let mut depth = 0i32;
    for c in text.chars() {
        if quotes.outside() && text.starts_with(['[', '{']) {
            depth += match c {
                '[' | '{' => 1,
                ']' | '}' => -1,
                _ => 0,
            };
        }
        quotes.read(before, c);
        before = c;
    }
    !quotes.outside() || depth > 0
}

/// Which quote a line is inside. A quote opens only where a scalar
/// starts (`don't` holds none).
#[derive(Default)]
struct Quotes(Option<char>, bool);

impl Quotes {
    fn outside(&self) -> bool {
        self.0.is_none()
    }

    fn read(&mut self, before: char, c: char) {
        match self.0 {
            Some('"') if self.1 => self.1 = false,
            Some('"') if c == '\\' => self.1 = true,
            Some(quote) if c == quote => self.0 = None,
            Some(_) => {}
            None if matches!(c, '"' | '\'')
                && (before.is_whitespace() || matches!(before, '[' | '{' | ',' | '(')) =>
            {
                self.0 = Some(c)
            }
            None => {}
        }
    }
}
