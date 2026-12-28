//! Go's own (the Go pack, `docs/go.md`, rung 0): its colours and those of
//! its module files, its symbols, and the declarations that take part in
//! inheritance.
//!
//! The symbols, as the IDEs' structure of a Go file lists them (Fleet
//! 1.48's Symbols tool on a Go file is unprobed; each choice an estimate):
//!
//! - A function is `f`, written with its type parameters, parameters and
//!   results as written (`Max[T int | float64](a, b T) T`).
//! - A struct type is a struct, an interface a trait (the interface's
//!   icon), any other named type (`type Color int`, an alias) a type.
//!   A struct's fields stand under it (an embedded one by its type's
//!   name), an interface's methods under it.
//! - A method is a method whose container is its receiver's type
//!   (`Square` of `(s *Square)`): it is written at the file's level and
//!   stands under that type where the file declares it as a struct, after
//!   its fields, as C++'s methods defined outside their class
//!   (`symbols::outline`); elsewhere it stays where it is written.
//! - A `const` is a constant, a `var` at the file's level a variable; a
//!   function's own names are its business.

use crate::relations::{Declaration, Role};
use crate::symbols::{Crumb, Shows, Symbol, SymbolKind};
use std::ops::Range;
use tree_sitter::Node;

/// Go's colours as Fleet 1.48 paints a `.go` file without its backend
/// (`docs/fleet-probe.md`, "Go: the colours of a file"). Fleet's text
/// highlighting tells a type by its place, not by what it is:
///
/// - Every word of the language is a keyword, and so are the predeclared
///   names Fleet knows: `true`, `false`, `nil`, `iota` and a builtin
///   function where it is called (`len`, `append`, `make`, `panic`).
/// - A type where it is used is painted as a keyword too (`int`,
///   `float64`, `error`, `any`, `Shape`, `*Square`, `[]Shape`, a type
///   parameter `T` where used, `fmt.Stringer` whole); a type's name where
///   it is declared, and a type parameter's, is the text's colour.
/// - A constant's name where it is declared is `identifier.constant`;
///   where used, the text's.
/// - Every other name is the text's colour: packages, functions and
///   methods where declared and where called, fields, parameters,
///   receivers, labels.
/// - Strings, raw strings and runes are strings, their escapes and `%v`
///   too; numbers are numbers.
/// - A struct field's tag is Fleet's `metadata.structTag.key.go` (the
///   text's colour); its first value (`"side"` of `json:"side"`) is laid
///   over it in `metadata.structTag.value.go`, and a build constraint's
///   `go:build` over its comment in `comment.buildConstraint.go`
///   ([`marks`]: a query cannot split a node).
const HIGHLIGHTS_GO: &str = r#"
(identifier) @variable
(field_identifier) @variable
(package_identifier) @variable

[
  "break" "case" "chan" "const" "continue" "default" "defer" "else"
  "fallthrough" "for" "func" "go" "goto" "if" "import" "interface" "map"
  "package" "range" "return" "select" "struct" "switch" "type" "var"
] @keyword

[(true) (false) (nil) (iota)] @keyword

(call_expression
  function: (identifier) @keyword
  (#match? @keyword "^(append|cap|clear|close|complex|copy|delete|imag|len|make|max|min|new|panic|print|println|real|recover)$"))

(type_identifier) @keyword
(qualified_type) @keyword
(type_spec name: (type_identifier) @variable)
(type_alias name: (type_identifier) @variable)

(const_spec name: (identifier) @constant)

[
  (interpreted_string_literal)
  (raw_string_literal)
  (rune_literal)
] @string

(field_declaration tag: (_) @go.tag)

[
  (int_literal)
  (float_literal)
  (imaginary_literal)
] @number

[
  "--" "-" "-=" ":=" "!" "!=" "..." "*" "*=" "/" "/=" "&" "&&" "&=" "&^" "&^="
  "%" "%=" "^" "^=" "+" "++" "+=" "<-" "<" "<<" "<<=" "<=" "=" "==" ">" ">="
  ">>" ">>=" "|" "|=" "||" "~"
] @operator

["(" ")" "[" "]" "{" "}"] @punctuation.bracket
["," "." ";" ":"] @punctuation.delimiter

(comment) @comment

; A qualified type whole, its package and dot too (`fmt.Stringer`).
(qualified_type
  package: (package_identifier) @keyword
  "." @keyword)
"#;

/// Go's highlight query.
/// Fleet's keys of Go's own that WEEP paints (three of its nine; the
/// others are its backend's semantic colours).
pub(crate) const TAG_KEY: &str = "metadata.structTag.key.go";
pub(crate) const TAG_VALUE: &str = "metadata.structTag.value.go";
pub(crate) const BUILD_CONSTRAINT: &str = "comment.buildConstraint.go";

/// The spans Fleet paints inside one node of the grammar's, over the bytes
/// `range` and cut to it, in order (`docs/fleet-probe.md`, "Go: the
/// colours of a file"):
///
/// - `//go:build linux && amd64`: its word `go:build` in
///   [`BUILD_CONSTRAINT`] (the text's colour in Fleet's themes), the `//`
///   and the condition staying the comment's. A comment that starts its
///   line with `//go:build` and a blank, as the `go` command reads one.
/// - A struct tag `` `json:"side" xml:"s,attr"` ``: its first value,
///   quotes and all, in [`TAG_VALUE`]; the rest stays [`TAG_KEY`], as
///   Fleet's text highlighting showed the backquotes and the later pairs.
///   (Fleet showed the first key `json:` in violet, the colour of no Go
///   key of its themes; it stays the tag's.) A raw string's tag alone.
pub(crate) fn marks<S: crate::Source + ?Sized>(
    tree: &tree_sitter::Tree,
    source: &S,
    range: Range<usize>,
) -> Vec<crate::Span> {
    let mut out = Vec::new();
    let mut cursor = tree.root_node().walk();
    let push = |out: &mut Vec<crate::Span>, at: Range<usize>, attribute| {
        let cut = at.start.max(range.start)..at.end.min(range.end);
        if cut.start < cut.end {
            out.push(crate::Span {
                range: cut,
                attribute,
            });
        }
    };
    // Every node that reaches into the range, in the text's order.
    'walk: loop {
        let node = cursor.node();
        let reaches = node.end_byte() > range.start && node.start_byte() < range.end;
        if reaches {
            let text = || bytes(source, node.byte_range());
            match node.kind() {
                "comment" if node.start_position().column == 0 => {
                    const WORD: &[u8] = b"//go:build";
                    let text = text();
                    let blank = matches!(text.get(WORD.len()), Some(b' ' | b'\t'));
                    if text.starts_with(WORD) && blank {
                        let start = node.start_byte();
                        push(&mut out, start + 2..start + WORD.len(), BUILD_CONSTRAINT);
                    }
                }
                "raw_string_literal" if cursor.field_name() == Some("tag") => {
                    if let Some(value) = first_tag_value(&text()) {
                        let start = node.start_byte();
                        push(&mut out, start + value.start..start + value.end, TAG_VALUE);
                    }
                }
                _ => {}
            }
            if node.kind() != "raw_string_literal" && cursor.goto_first_child() {
                continue;
            }
        }
        while !cursor.goto_next_sibling() {
            if !cursor.goto_parent() {
                break 'walk;
            }
        }
    }
    out
}

/// The bytes `range` of `source`.
pub(crate) fn bytes<S: crate::Source + ?Sized>(source: &S, range: Range<usize>) -> Vec<u8> {
    let mut out = Vec::with_capacity(range.len());
    let mut at = range.start;
    while at < range.end {
        let piece = source.piece_at(at);
        if piece.is_empty() {
            break;
        }
        let take = piece.len().min(range.end - at);
        out.extend_from_slice(&piece[..take]);
        at += take;
    }
    out
}

/// The first value of a raw string's struct tag (`` `json:"side"` ``:
/// `"side"` with its quotes), by `reflect.StructTag`'s reading: blanks, a
/// key of anything but blanks, quotes, colons and control chars, a colon,
/// a quoted value with its escapes. `None` for a tag of another form.
fn first_tag_value(tag: &[u8]) -> Option<Range<usize>> {
    let inner = tag.strip_prefix(b"`")?;
    let mut at = inner.iter().take_while(|b| **b == b' ').count();
    let key = inner[at..]
        .iter()
        .take_while(|b| **b > b' ' && !matches!(**b, b':' | b'"' | 0x7f | b'`'))
        .count();
    at += key;
    if key == 0 || inner.get(at) != Some(&b':') || inner.get(at + 1) != Some(&b'"') {
        return None;
    }
    let start = at + 1;
    let mut end = start + 1;
    loop {
        match *inner.get(end)? {
            b'"' => break,
            b'`' | b'\n' => return None,
            b'\\' => end += 2,
            _ => end += 1,
        }
    }
    // Against the tag's own start: one byte for the backquote.
    Some(start + 1..end + 2)
}

pub(crate) fn go_highlights() -> &'static str {
    HIGHLIGHTS_GO
}

/// `go.mod` as Fleet 1.48 paints it ("Go Modules", seen): the directives'
/// words keywords, the module's own path a type, every other module path
/// and a replacement's folder a string, versions and the `go` line's
/// version numbers. Fleet's text highlighting does not know `toolchain`
/// (it left the line the text's colour); WEEP paints it, and Go 1.24's
/// `tool` and 1.25's `ignore`, as the other directives (estimates).
pub(crate) const GOMOD_HIGHLIGHTS: &str = r#"
[
  "module" "go" "toolchain" "require" "exclude" "replace" "retract" "tool" "ignore"
] @keyword

(module_path) @string
(module_directive (module_path) @type)
(file_path) @string
(tool) @string
(version) @number
(go_version) @number
(toolchain_name) @number
"=>" @operator
["(" ")" "[" "]"] @punctuation.bracket
"," @punctuation.delimiter
(comment) @comment
"#;

/// `go.work`, which Fleet reads as a `go.mod` ("Go Modules", seen): `go`
/// and `replace` keywords, paths strings, versions numbers. Fleet left
/// `use` the text's colour (its highlighting has no such word); WEEP
/// paints it as the other directives (an estimate).
pub(crate) const GOWORK_HIGHLIGHTS: &str = r#"
["go" "use" "replace"] @keyword
(module_path) @string
(file_path) @string
(version) @number
(go_version) @number
"=>" @operator
["(" ")"] @punctuation.bracket
(comment) @comment
"#;

/// `go.sum`, which Fleet 1.48 shows as plain text: WEEP paints its module
/// paths and versions as `go.mod`'s, its hashes plain (estimates).
pub(crate) const GOSUM_HIGHLIGHTS: &str = r#"
(module_path) @string
(module_version) @number
(hash_version) @keyword
"#;

/// Enter after a `switch`'s or a `select`'s clause (`case x:`,
/// `default:`) goes one level in; any other line is the brackets' rule.
pub(crate) fn step_after(line: &str) -> crate::indent::Step {
    let code = line.split("//").next().unwrap_or(line).trim();
    let clause = code.starts_with("case ") || code == "default:" || code.starts_with("default :");
    if clause && code.ends_with(':') {
        crate::indent::Step::Deeper
    } else {
        crate::indent::Step::Same
    }
}

/// How deep the walk follows nested declarations.
const DEEPEST: usize = 64;

/// The symbols of a Go file (the module's doc above).
pub(crate) fn walk(root: Node<'_>, text: &str, out: &mut Vec<Symbol>) {
    let mut cursor = root.walk();
    for child in root.named_children(&mut cursor) {
        match child.kind() {
            "function_declaration" => function(child, text, out),
            "method_declaration" => method(child, text, out),
            "type_declaration" => {
                let mut cursor = child.walk();
                for spec in child.named_children(&mut cursor) {
                    if matches!(spec.kind(), "type_spec" | "type_alias") {
                        type_spec(spec, child, text, 0, None, out, DEEPEST);
                    }
                }
            }
            "const_declaration" => specs(child, text, SymbolKind::Constant, out),
            "var_declaration" => specs(child, text, SymbolKind::Variable, out),
            _ => {}
        }
    }
}

fn function(node: Node<'_>, text: &str, out: &mut Vec<Symbol>) {
    let Some(name) = node.child_by_field_name("name") else {
        return;
    };
    let after = signature_after(node, text, &["type_parameters", "parameters", "result"]);
    push(
        out,
        text,
        name.byte_range(),
        &after,
        SymbolKind::Function,
        node,
        0,
        None,
    );
}

fn method(node: Node<'_>, text: &str, out: &mut Vec<Symbol>) {
    let Some(name) = node.child_by_field_name("name") else {
        return;
    };
    let after = signature_after(node, text, &["parameters", "result"]);
    let receiver = receiver_type(node).and_then(|n| text.get(n.byte_range()));
    push(
        out,
        text,
        name.byte_range(),
        &after,
        SymbolKind::Method,
        node,
        0,
        receiver,
    );
}

/// The name of a method's receiver's type: `Square` of `(s *Square)` or
/// of `(p *Pair[K, V])`.
fn receiver_type(method: Node<'_>) -> Option<Node<'_>> {
    let list = method.child_by_field_name("receiver")?;
    let mut cursor = list.walk();
    let parameter = list
        .named_children(&mut cursor)
        .find(|c| c.kind() == "parameter_declaration")?;
    let mut ty = parameter.child_by_field_name("type")?;
    loop {
        match ty.kind() {
            "pointer_type" | "parenthesized_type" => ty = ty.named_child(0)?,
            "generic_type" => ty = ty.child_by_field_name("type")?,
            "type_identifier" => return Some(ty),
            _ => return None,
        }
    }
}

/// A type's row, then its fields or methods. `item` is the declaration
/// the row's lines are taken from (a `type (…)` group's spec alone where
/// it holds several).
fn type_spec(
    spec: Node<'_>,
    declaration: Node<'_>,
    text: &str,
    depth: usize,
    container: Option<&str>,
    out: &mut Vec<Symbol>,
    limit: usize,
) {
    if limit == 0 {
        return;
    }
    let Some(name) = spec.child_by_field_name("name") else {
        return;
    };
    let Some(label) = text.get(name.byte_range()) else {
        return;
    };
    let body = spec.child_by_field_name("type");
    let kind = match body.map(|b| b.kind()) {
        Some("struct_type") => SymbolKind::Struct,
        Some("interface_type") => SymbolKind::Trait,
        _ => SymbolKind::Type,
    };
    let grouped = declaration.named_child_count() > 1;
    let item = if grouped { spec } else { declaration };
    let parameters = spec
        .child_by_field_name("type_parameters")
        .and_then(|p| text.get(p.byte_range()))
        .map(squeeze)
        .unwrap_or_default();
    push(
        out,
        text,
        name.byte_range(),
        &parameters,
        kind,
        item,
        depth,
        container,
    );
    let Some(body) = body else {
        return;
    };
    match kind {
        SymbolKind::Struct => fields(body, text, depth + 1, label, out),
        SymbolKind::Trait => interface_methods(body, text, depth + 1, label, out),
        _ => {}
    }
}

fn fields(structure: Node<'_>, text: &str, depth: usize, owner: &str, out: &mut Vec<Symbol>) {
    let Some(list) = first_named(structure, "field_declaration_list") else {
        return;
    };
    let mut cursor = list.walk();
    for field in list.named_children(&mut cursor) {
        if field.kind() != "field_declaration" {
            continue;
        }
        let ty = field.child_by_field_name("type");
        let typed = ty
            .and_then(|t| text.get(t.byte_range()))
            .map(squeeze)
            .unwrap_or_default();
        let mut names = field.walk();
        let named: Vec<Node> = field.children_by_field_name("name", &mut names).collect();
        if named.is_empty() {
            // An embedded field, by its type's name (`Canvas` of `*Canvas`).
            let Some(ty) = ty else { continue };
            let mut inner = ty;
            while let Some(next) = match inner.kind() {
                "pointer_type" => inner.named_child(0),
                "generic_type" => inner.child_by_field_name("type"),
                "qualified_type" => inner.child_by_field_name("name"),
                _ => None,
            } {
                inner = next;
            }
            push(
                out,
                text,
                inner.byte_range(),
                "",
                SymbolKind::Field,
                field,
                depth,
                Some(owner),
            );
            continue;
        }
        for name in named {
            push(
                out,
                text,
                name.byte_range(),
                &format!(" {typed}"),
                SymbolKind::Field,
                field,
                depth,
                Some(owner),
            );
        }
    }
}

fn interface_methods(
    interface: Node<'_>,
    text: &str,
    depth: usize,
    owner: &str,
    out: &mut Vec<Symbol>,
) {
    let mut cursor = interface.walk();
    for element in interface.named_children(&mut cursor) {
        if element.kind() != "method_elem" {
            continue;
        }
        let Some(name) = element.child_by_field_name("name") else {
            continue;
        };
        let after = signature_after(element, text, &["parameters", "result"]);
        push(
            out,
            text,
            name.byte_range(),
            &after,
            SymbolKind::Method,
            element,
            depth,
            Some(owner),
        );
        // Not a method written outside its type: no home to find.
        let last = out.len() - 1;
        out[last].container = None;
    }
}

/// The names of a `const` or `var` declaration, each spec's, in a group
/// or alone.
fn specs(declaration: Node<'_>, text: &str, kind: SymbolKind, out: &mut Vec<Symbol>) {
    let mut cursor = declaration.walk();
    let mut list = Vec::new();
    for child in declaration.named_children(&mut cursor) {
        match child.kind() {
            "const_spec" | "var_spec" => list.push(child),
            "var_spec_list" => {
                let mut inner = child.walk();
                list.extend(
                    child
                        .named_children(&mut inner)
                        .filter(|c| c.kind() == "var_spec"),
                );
            }
            _ => {}
        }
    }
    let grouped = list.len() > 1;
    for spec in list {
        let item = if grouped { spec } else { declaration };
        let typed = spec
            .child_by_field_name("type")
            .and_then(|t| text.get(t.byte_range()))
            .map(|t| format!(" {}", squeeze(t)))
            .unwrap_or_default();
        let mut names = spec.walk();
        for name in spec.children_by_field_name("name", &mut names) {
            if name.kind() == "identifier" && text.get(name.byte_range()) != Some("_") {
                push(out, text, name.byte_range(), &typed, kind, item, 0, None);
            }
        }
    }
}

/// What a row writes after a name: the fields of `node` named, as
/// written, with a space before a result.
fn signature_after(node: Node<'_>, text: &str, parts: &[&str]) -> String {
    let mut after = String::new();
    for part in parts {
        if let Some(t) = node
            .child_by_field_name(part)
            .and_then(|p| text.get(p.byte_range()))
        {
            if *part == "result" {
                after.push(' ');
            }
            after.push_str(&squeeze(t));
        }
    }
    after
}

fn first_named<'n>(node: Node<'n>, kind: &str) -> Option<Node<'n>> {
    let mut cursor = node.walk();
    let found = node.named_children(&mut cursor).find(|c| c.kind() == kind);
    found
}

#[allow(clippy::too_many_arguments)]
fn push(
    out: &mut Vec<Symbol>,
    text: &str,
    name: Range<usize>,
    after: &str,
    kind: SymbolKind,
    item: Node<'_>,
    depth: usize,
    container: Option<&str>,
) {
    let Some(label) = text.get(name.clone()) else {
        return;
    };
    out.push(Symbol {
        name: label.to_string(),
        signature: format!("{label}{after}"),
        kind,
        range: name,
        row: item.start_position().row,
        start: item.start_byte(),
        end: item.end_byte(),
        depth,
        container: container.map(str::to_string),
        shows: Shows::ALL,
        crumb: Crumb::Name,
    });
}

fn squeeze(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

// ---- Inheritance -----------------------------------------------------------------------

/// Go's inheritance is its interfaces, met by any type whose methods
/// match: an interface is a type others implement and its methods its
/// members; every method with a receiver may implement an interface's
/// method, so it is inheriting, its container the receiver's type (where
/// the type hierarchy is asked, gopls' `textDocument/typeHierarchy`).
pub(crate) fn declarations(root: Node<'_>, text: &str, out: &mut Vec<Declaration>) {
    let mut cursor = root.walk();
    for child in root.named_children(&mut cursor) {
        match child.kind() {
            "type_declaration" => {
                let mut specs = child.walk();
                for spec in child.named_children(&mut specs) {
                    interface_declarations(spec, child, text, out);
                }
            }
            "method_declaration" => {
                let (Some(name), Some(receiver)) =
                    (child.child_by_field_name("name"), receiver_type(child))
                else {
                    continue;
                };
                out.push(Declaration {
                    role: Role::Inheriting,
                    name: text.get(name.byte_range()).unwrap_or_default().to_string(),
                    name_range: name.byte_range(),
                    range: child.byte_range(),
                    container: Some(receiver.byte_range()),
                    concrete: false,
                    reach: Default::default(),
                    parts: false,
                });
            }
            _ => {}
        }
    }
}

fn interface_declarations(
    spec: Node<'_>,
    declaration: Node<'_>,
    text: &str,
    out: &mut Vec<Declaration>,
) {
    if spec.kind() != "type_spec" {
        return;
    }
    let (Some(name), Some(body)) = (
        spec.child_by_field_name("name"),
        spec.child_by_field_name("type"),
    ) else {
        return;
    };
    if body.kind() != "interface_type" {
        return;
    }
    let range = if declaration.named_child_count() > 1 {
        spec.byte_range()
    } else {
        declaration.byte_range()
    };
    out.push(Declaration {
        role: Role::Type,
        name: text.get(name.byte_range()).unwrap_or_default().to_string(),
        name_range: name.byte_range(),
        range,
        container: None,
        concrete: false,
        reach: Default::default(),
        parts: false,
    });
    let mut cursor = body.walk();
    for element in body.named_children(&mut cursor) {
        let Some(member) = element
            .child_by_field_name("name")
            .filter(|_| element.kind() == "method_elem")
        else {
            continue;
        };
        out.push(Declaration {
            role: Role::Member,
            name: text
                .get(member.byte_range())
                .unwrap_or_default()
                .to_string(),
            name_range: member.byte_range(),
            range: element.byte_range(),
            container: Some(name.byte_range()),
            concrete: false,
            reach: Default::default(),
            parts: false,
        });
    }
}

/// A `go.mod` or `go.work` directive's block (`require (` … `)`) over
/// several rows: from its `(` to its `)`.
pub(crate) fn directive_fold(node: Node<'_>) -> Option<crate::Fold> {
    let mut cursor = node.walk();
    let children: Vec<Node> = node.children(&mut cursor).collect();
    let open = children.iter().find(|c| c.kind() == "(")?;
    let close = children.iter().rev().find(|c| c.kind() == ")")?;
    let start_row = open.start_position().row;
    let end_row = close.start_position().row;
    (end_row > start_row).then(|| crate::Fold {
        start_row,
        end_row,
        inner: open.end_byte()..close.start_byte(),
        ends: node.start_byte()..close.start_byte(),
        dashed: false,
    })
}
