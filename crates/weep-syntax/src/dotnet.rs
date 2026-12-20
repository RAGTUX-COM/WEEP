//! The C# and F# pack's rung 0 (`docs/csharp.md`, "Rung 0: text"): the
//! grammars' colours on Fleet's keys as Fleet 1.48 paints a `.cs` and an
//! `.fs` file with Smart Mode off (`docs/fleet-probe.md`, "C# and F#: the
//! colours of a file"; `tests/dotnet.rs` holds each token), and their
//! symbols.
//!
//! The queries are WEEP's own, written for the grammars' nodes (the
//! grammars' stock queries are Neovim's and paint differently): the last
//! pattern on a node wins, so a kind of name is first what every name is
//! and then what its place makes it.
//!
//! Symbols. C#: namespaces, classes, records, structs, interfaces, enums
//! and their members, delegates, methods, constructors, properties,
//! indexers, events, fields and constants, a local function
//! listed and found but never declared (`Shows::FOUND`, as Python's nested
//! functions). F#: modules and namespaces, types (unions with their cases,
//! records with their fields, classes, interfaces, abbreviations),
//! exceptions, members, a module's `let` functions and values, `val`s of a
//! signature file. Every kind is an estimate: Fleet's Symbols tool was not
//! seen on .NET files.

use crate::indent::Step;
use crate::symbols::{Crumb, Shows, Symbol, SymbolKind};
use std::ops::Range;
use tree_sitter::Node;

/// C# as Fleet paints it (measured, `tests/dotnet.rs`):
///
/// - Every word of the language is a keyword, the built-in types (`int`,
///   `string`, `void`), `var`, `this`, `base`, `nameof`, `true`, `false`
///   and `null` among them.
/// - A type's name is a type wherever it stands, a namespace's too (in a
///   `using`, after `namespace`), an attribute's name; but a name before a
///   member's `.` (`Console.WriteLine`) is plain, as Fleet has no way to
///   tell a type there from a variable.
/// - A struct's and an enum's name where declared take Fleet's colour of
///   a type parameter (`type.value`).
/// - A method's name where declared is painted as a call is; a
///   constructor's is its type's.
/// - A field, a property, an event, a constant, an enum's member and a
///   record's positional property are fields where declared, and where
///   read after a `.`; a name alone is plain.
/// - Strings, characters and their escapes are strings; an interpolated
///   string's `{` is too, its expression code and its `}` plain.
///
/// By analogy (estimates, `the_rest_is_painted_by_analogy`): the
/// preprocessor's words as C's (`metadata`), a type parameter as a type,
/// a lambda's and a method's parameters as parameters (the text's colour),
/// LINQ's words as keywords.
pub(crate) const CSHARP_HIGHLIGHTS: &str = r##"
(identifier) @variable

[
  (comment)
] @comment
(documentation_comment) @comment.documentation

[
  (integer_literal)
  (real_literal)
] @number

[
  (string_literal)
  (verbatim_string_literal)
  (raw_string_literal)
  (character_literal)
] @string

(interpolated_string_expression
  [
    (interpolation_start)
    (interpolation_quote)
    (string_content)
    (escape_sequence)
    "\""
  ] @string)
(interpolation) @embedded
(interpolation . (interpolation_brace) @string)
(interpolation_format_clause) @string

[
  (modifier)
  (implicit_type)
  (predefined_type)
  (boolean_literal)
  (null_literal)
  "this"
  "base"
  "add"
  "alias"
  "as"
  "break"
  "case"
  "catch"
  "checked"
  "class"
  "const"
  "continue"
  "default"
  "delegate"
  "do"
  "else"
  "enum"
  "event"
  "explicit"
  "extern"
  "finally"
  "fixed"
  "for"
  "foreach"
  "global"
  "goto"
  "if"
  "implicit"
  "in"
  "init"
  "interface"
  "is"
  "lock"
  "namespace"
  "new"
  "notnull"
  "operator"
  "out"
  "params"
  "record"
  "ref"
  "remove"
  "return"
  "scoped"
  "sizeof"
  "stackalloc"
  "static"
  "struct"
  "switch"
  "throw"
  "try"
  "typeof"
  "unchecked"
  "unmanaged"
  "unsafe"
  "using"
  "when"
  "where"
  "while"
  "with"
  "yield"
  "get"
  "set"
  "await"
  "and"
  "or"
  "not"
  "var"
] @keyword

(from_clause "from" @keyword)
(let_clause "let" @keyword)
(where_clause "where" @keyword)
(join_clause ["join" "on" "equals"] @keyword)
(join_into_clause "into" @keyword)
(order_by_clause ["orderby" "ascending" "descending"] @keyword)
(group_clause ["group" "by"] @keyword)
(select_clause "select" @keyword)
(query_expression "into" @keyword)
(type_parameter_constraints_clause "where" @keyword)

"#" @attribute
(preproc_if "if" @attribute)
(preproc_endif "endif" @attribute)
(preproc_region "region" @attribute)
(preproc_endregion "endregion" @attribute)
(preproc_define "define" @attribute)
(preproc_undef "undef" @attribute)
(preproc_error "error" @attribute)
(preproc_warning "warning" @attribute)
(preproc_line "line" @attribute)
(preproc_pragma "pragma" @attribute)
(preproc_nullable "nullable" @attribute)
(preproc_else) @comment
(preproc_region content: (preproc_arg) @comment)
(preproc_endregion content: (preproc_arg) @comment)
(shebang_directive) @comment
(ignored_directive) @attribute

(using_directive (identifier) @type)
(using_directive name: (identifier) @type)
(qualified_name (identifier) @type)
(namespace_declaration name: (identifier) @type)
(file_scoped_namespace_declaration name: (identifier) @type)
(attribute name: (identifier) @type)

(class_declaration name: (identifier) @type)
(interface_declaration name: (identifier) @type)
(record_declaration name: (identifier) @type)
(delegate_declaration name: (identifier) @type)
(struct_declaration name: (identifier) @type.value)
(enum_declaration name: (identifier) @type.value)
(constructor_declaration name: (identifier) @type)
(destructor_declaration name: (identifier) @type)

(_ type: (identifier) @type)
(_ returns: (identifier) @type)
(generic_name (identifier) @type)
(type_argument_list (identifier) @type)
(base_list (identifier) @type)
(primary_constructor_base_type type: (identifier) @type)
(type_parameter name: (identifier) @type)
(type_parameter_constraints_clause (identifier) @type)
(type_parameter_constraint (identifier) @type)
(as_expression right: (identifier) @type)
(is_expression right: (identifier) @type)
(array_type type: (identifier) @type)

(parameter name: (identifier) @variable.parameter)
(implicit_parameter) @variable.parameter
(record_declaration
  (parameter_list (parameter name: (identifier) @property)))

(field_declaration
  (variable_declaration (variable_declarator name: (identifier) @property)))
(event_field_declaration
  (variable_declaration (variable_declarator name: (identifier) @property)))
(property_declaration name: (identifier) @property)
(event_declaration name: (identifier) @property)
(enum_member_declaration name: (identifier) @constant)
(member_access_expression name: (identifier) @property)
(member_binding_expression name: (identifier) @property)

(method_declaration name: (identifier) @function)
(local_function_statement name: (identifier) @function)
(invocation_expression function: (identifier) @function)
(invocation_expression function: (generic_name (identifier) @function))
(invocation_expression
  function: (member_access_expression name: (identifier) @function))
(invocation_expression
  function: (member_access_expression name: (generic_name (identifier) @function)))
(invocation_expression
  function: (member_binding_expression name: (identifier) @function))
((invocation_expression function: (identifier) @keyword)
 (#eq? @keyword "nameof"))
"##;

/// What F#'s two grammars share, as Fleet paints an `.fs` file (measured,
/// `tests/dotnet.rs`):
///
/// - Every word of the language is a keyword, `true`, `false` and `null`
///   too; the built-in types (`int`, `float`, `unit`) are types.
/// - A module's and a namespace's name, after `module`, `namespace` and
///   `open`, is a type's; so is a type's name anywhere.
/// - An attribute's `[<` and `>]` are `metadata`, its name a type.
/// - A union's case where declared is a constant, a record's field a field.
/// - An abstract member's name is a function's declaration.
pub(crate) const FSHARP_COMMON: &str = r#"
(identifier) @variable

[
  (line_comment)
  (block_comment)
] @comment
(xml_doc) @comment.documentation

[
  (xint)
  (int)
  (int16)
  (uint16)
  (int32)
  (uint32)
  (int64)
  (uint64)
  (nativeint)
  (unativeint)
  (ieee32)
  (ieee64)
  (float)
  (decimal)
] @number

[
  (string)
  (triple_quoted_string)
  (verbatim_string)
  (char)
  (bytearray)
  (verbatim_bytearray)
] @string

[
  (bool)
  "null"
] @keyword

(attributes ["[<" ">]"] @attribute)
(attribute (simple_type (long_identifier (identifier) @type)))

(simple_type (long_identifier (identifier) @type))
(atomic_type (long_identifier (identifier) @type))
(type_argument) @type
(type_name type_name: (identifier) @type)
(type_name type_name: (long_identifier (identifier) @type))
(exception_definition exception_name: (long_identifier (identifier) @type))
(named_module name: (long_identifier (identifier) @type))
(namespace name: (long_identifier (identifier) @type))
(import_decl (long_identifier (identifier) @type))
(module_defn (identifier) @type)
(module_abbrev (identifier) @type)
(module_abbrev (long_identifier (identifier) @type))

(union_type_case (identifier) @constant)
(enum_type_case (identifier) @constant)
(record_fields (record_field . (identifier) @property))
(union_type_field . (identifier) @property)

(member_signature . (identifier) @function.declaration)
(member_defn "static" (member_signature . (identifier) @function.static))
(argument_name_spec name: (identifier) @variable.parameter)
"#;

/// F#'s keywords, its source grammar's and its signature grammar's alike
/// (each takes those its tokens have: [`keywords_of`]).
const FSHARP_KEYWORDS: &[&str] = &[
    "abstract",
    "and",
    "as",
    "assert",
    "base",
    "begin",
    "class",
    "default",
    "delegate",
    "do",
    "do!",
    "done",
    "downcast",
    "downto",
    "elif",
    "else",
    "end",
    "enum",
    "exception",
    "extern",
    "for",
    "fun",
    "function",
    "global",
    "if",
    "in",
    "inherit",
    "inline",
    "interface",
    "lazy",
    "let",
    "let!",
    "match",
    "match!",
    "member",
    "module",
    "mutable",
    "namespace",
    "new",
    "not",
    "of",
    "open",
    "or",
    "override",
    "private",
    "internal",
    "public",
    "rec",
    "return",
    "return!",
    "select",
    "sig",
    "static",
    "struct",
    "then",
    "to",
    "try",
    "finally",
    "type",
    "upcast",
    "use",
    "use!",
    "val",
    "void",
    "when",
    "while",
    "with",
    "yield",
    "yield!",
    "and!",
    "const",
    "fixed",
    "#r",
    "#load",
    "#nowarn",
    "#if",
    "#else",
    "#endif",
    "#line",
    "#help",
    "#quit",
    "#time",
    "#I",
];

/// The patterns of F#'s source grammar alone (after [`FSHARP_COMMON`]):
///
/// - A function's name where `let` declares it is a declaration (white,
///   semi-bold); a value's name is plain.
/// - A member's name with arguments where declared is a declaration, one
///   without (a property) a field, a static member's Fleet's
///   `identifier.method.static`; the self identifier (`this`, `_`) is
///   `identifier.this`.
/// - The head of an application is a call (`printfn`, `Some`, `float`,
///   `List.map`'s `map`, `shape.Area`'s `Area`), and so is a computation
///   expression's builder (`async`); the type after `new` and `inherit`
///   is a type.
/// - An interpolated string is a string, its expressions code.
const FSHARP_SOURCE: &str = r#"
[
  (format_string)
  (format_triple_quoted_string)
] @string
(format_string_eval) @embedded
(format_string_eval ["{" "}"] @string)

(function_declaration_left . (identifier) @function.declaration)
(argument_patterns (long_identifier (identifier) @variable.parameter))
(argument_patterns (identifier_pattern (long_identifier_or_op (identifier) @variable.parameter)))
(typed_pattern (identifier_pattern (long_identifier_or_op (identifier) @variable.parameter)))
(primary_constr_args (identifier_pattern (long_identifier_or_op (identifier) @variable.parameter)))

(method_or_prop_defn
  name: (property_or_ident (identifier) @property))
(method_or_prop_defn
  name: (property_or_ident method: (identifier) @property))
(method_or_prop_defn
  name: (property_or_ident (identifier) @function.declaration)
  args: (_))
(method_or_prop_defn
  name: (property_or_ident method: (identifier) @function.declaration)
  args: (_))
(member_defn "static"
  (method_or_prop_defn
    name: (property_or_ident (identifier) @function.static)))
(member_defn "static"
  (method_or_prop_defn
    name: (property_or_ident method: (identifier) @function.static)))
(member_defn (property_or_ident (identifier) @property))
(property_or_ident instance: (identifier) @variable.builtin)

(ce_expression . (long_identifier_or_op (identifier) @function))

(application_expression
  . (long_identifier_or_op (identifier) @function))
(application_expression
  . (long_identifier_or_op (long_identifier (identifier) @function .)))
(application_expression
  . (dot_expression field: (long_identifier_or_op (identifier) @function)))
(application_expression
  . (infix_expression (long_identifier_or_op (identifier) @function) .))
(application_expression
  . (infix_expression (long_identifier_or_op (long_identifier (identifier) @function .)) .))

(prefixed_expression "new"
  (application_expression . (long_identifier_or_op (identifier) @type)))
(prefixed_expression "new"
  (application_expression . (long_identifier_or_op (long_identifier (identifier) @type))))
(prefixed_expression "new"
  (long_identifier_or_op (long_identifier (identifier) @type)))
(class_inherits_decl (simple_type (long_identifier (identifier) @type)))

((long_identifier_or_op (long_identifier . (identifier) @variable.builtin))
 (#any-of? @variable.builtin "this" "base"))
"#;

/// The patterns of F#'s signature grammar alone: a `val`'s name is a
/// declaration.
const FSHARP_SIGNATURE: &str = r#"
(value_definition
  (value_declaration_left
    (identifier_pattern (long_identifier_or_op (identifier) @function.declaration))))
"#;

/// The keywords of `grammar` as one pattern: those of [`FSHARP_KEYWORDS`]
/// the grammar has as tokens.
fn keywords_of(grammar: &tree_sitter::Language) -> String {
    let words: Vec<String> = FSHARP_KEYWORDS
        .iter()
        .filter(|w| grammar.id_for_node_kind(w, false) != 0)
        .map(|w| format!("{w:?}"))
        .collect();
    format!("[\n  {}\n] @keyword\n", words.join("\n  "))
}

/// F#'s source files' and scripts' highlight query.
pub(crate) fn fsharp_highlights() -> String {
    let grammar: tree_sitter::Language = tree_sitter_fsharp::LANGUAGE_FSHARP.into();
    format!(
        "{FSHARP_COMMON}\n{}\n{FSHARP_SOURCE}",
        keywords_of(&grammar)
    )
}

/// F#'s signature files' highlight query.
pub(crate) fn fsharp_signature_highlights() -> String {
    let grammar: tree_sitter::Language = tree_sitter_fsharp::LANGUAGE_SIGNATURE.into();
    format!(
        "{FSHARP_COMMON}\n{}\n{FSHARP_SIGNATURE}",
        keywords_of(&grammar)
    )
}

/// How deep the walks follow nested declarations.
const DEEPEST: usize = 200;

#[derive(Clone, Copy)]
struct Place<'t> {
    depth: usize,
    container: Option<&'t str>,
    /// Inside a method's body: its local functions are listed and found,
    /// never declared (`Shows::FOUND`).
    local: bool,
}

const TOP: Place<'static> = Place {
    depth: 0,
    container: None,
    local: false,
};

/// One row: `name`'s bytes, `after` written after it (parameters, a
/// type), `item` the lines it holds.
fn push(
    out: &mut Vec<Symbol>,
    text: &str,
    name: Range<usize>,
    after: Option<&str>,
    kind: SymbolKind,
    item: Node<'_>,
    place: Place<'_>,
) {
    let Some(label) = text.get(name.clone()) else {
        return;
    };
    out.push(Symbol {
        name: label.to_string(),
        signature: format!("{label}{}", after.unwrap_or_default()),
        kind,
        range: name,
        row: item.start_position().row,
        start: item.start_byte(),
        end: item.end_byte(),
        depth: place.depth,
        container: place.container.map(str::to_string),
        shows: if place.local {
            Shows::FOUND
        } else {
            Shows::ALL
        },
        crumb: Crumb::Name,
    });
}

/// `text` on one line, its runs of white space one space.
fn squeeze(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// `node`'s named children.
fn named(node: Node<'_>) -> Vec<Node<'_>> {
    let mut cursor = node.walk();
    node.named_children(&mut cursor).collect()
}

/// `node`'s children, its tokens too.
fn all(node: Node<'_>) -> Vec<Node<'_>> {
    let mut cursor = node.walk();
    node.children(&mut cursor).collect()
}

fn field_text<'t>(node: Node<'_>, field: &str, text: &'t str) -> Option<&'t str> {
    text.get(node.child_by_field_name(field)?.byte_range())
}

/// C#'s symbols.
pub(crate) fn walk_csharp(root: Node<'_>, text: &str, out: &mut Vec<Symbol>) {
    csharp_members(root, text, TOP, out, DEEPEST);
}

/// The declarations among `node`'s children (a file, a namespace's or a
/// type's body), each with what it declares inside.
fn csharp_members<'t>(
    node: Node<'_>,
    text: &'t str,
    place: Place<'t>,
    out: &mut Vec<Symbol>,
    limit: usize,
) {
    if limit == 0 {
        return;
    }
    let mut cursor = node.walk();
    // A file-scoped namespace's declarations are its own (the grammar puts
    // them after it, as its siblings, or inside it, by version).
    let mut inside = place;
    for child in node.named_children(&mut cursor) {
        csharp_declaration(child, text, &mut inside, out, limit);
    }
}

fn csharp_declaration<'t>(
    child: Node<'_>,
    text: &'t str,
    place: &mut Place<'t>,
    out: &mut Vec<Symbol>,
    limit: usize,
) {
    let kind = match child.kind() {
        "namespace_declaration" | "file_scoped_namespace_declaration" => SymbolKind::Module,
        "class_declaration" | "record_declaration" => SymbolKind::Class,
        "struct_declaration" => SymbolKind::Struct,
        "interface_declaration" => SymbolKind::Trait,
        "enum_declaration" => SymbolKind::Enum,
        "delegate_declaration" => SymbolKind::Type,
        "method_declaration"
        | "constructor_declaration"
        | "destructor_declaration"
        | "operator_declaration"
        | "conversion_operator_declaration" => SymbolKind::Method,
        "local_function_statement" => SymbolKind::Function,
        "property_declaration" | "indexer_declaration" | "event_declaration" => SymbolKind::Key,
        "field_declaration" | "event_field_declaration" => {
            let constant = named(child)
                .into_iter()
                .any(|m| m.kind() == "modifier" && text.get(m.byte_range()) == Some("const"));
            let Some(declaration) = named(child)
                .into_iter()
                .find(|n| n.kind() == "variable_declaration")
            else {
                return;
            };
            let ty = field_text(declaration, "type", text).map(|t| format!(": {}", squeeze(t)));
            let mut cursor = declaration.walk();
            for declarator in declaration.named_children(&mut cursor) {
                if declarator.kind() != "variable_declarator" {
                    continue;
                }
                if let Some(name) = declarator.child_by_field_name("name") {
                    let kind = if constant {
                        SymbolKind::Constant
                    } else {
                        SymbolKind::Field
                    };
                    push(
                        out,
                        text,
                        name.byte_range(),
                        ty.as_deref(),
                        kind,
                        child,
                        *place,
                    );
                }
            }
            return;
        }
        "enum_member_declaration" => {
            if let Some(name) = child.child_by_field_name("name") {
                push(
                    out,
                    text,
                    name.byte_range(),
                    None,
                    SymbolKind::Variant,
                    child,
                    *place,
                );
            }
            return;
        }
        // Statements of a top-level program, a method's body: local
        // functions inside are searched for.
        "global_statement"
        | "block"
        | "declaration_list"
        | "enum_member_declaration_list"
        | "razor_block" => {
            csharp_members(child, text, *place, out, limit - 1);
            return;
        }
        _ => return,
    };
    // An indexer's name is `this`.
    let name = match child.kind() {
        "indexer_declaration" => all(child).into_iter().find(|c| c.kind() == "this"),
        "operator_declaration" => child.child_by_field_name("operator"),
        "conversion_operator_declaration" => child.child_by_field_name("type"),
        _ => child.child_by_field_name("name"),
    };
    let Some(name) = name else {
        return;
    };
    let after = match kind {
        SymbolKind::Method | SymbolKind::Function => child
            .child_by_field_name("parameters")
            .and_then(|p| text.get(p.byte_range()))
            .map(|p| {
                let returns = field_text(child, "returns", text)
                    .or_else(|| field_text(child, "type", text))
                    .map(|r| format!(": {}", squeeze(r)))
                    .unwrap_or_default();
                format!("{}{returns}", squeeze(p))
            }),
        SymbolKind::Key => {
            let ty = field_text(child, "type", text).map(|t| format!(": {}", squeeze(t)));
            match child.kind() {
                "indexer_declaration" => child
                    .child_by_field_name("parameters")
                    .and_then(|p| text.get(p.byte_range()))
                    .map(|p| format!("{}{}", squeeze(p), ty.clone().unwrap_or_default())),
                _ => ty,
            }
        }
        // A record's or a class's primary constructor.
        SymbolKind::Class | SymbolKind::Struct => named(child)
            .into_iter()
            .find(|c| c.kind() == "parameter_list")
            .and_then(|p| text.get(p.byte_range()))
            .map(squeeze),
        SymbolKind::Type => child
            .child_by_field_name("parameters")
            .and_then(|p| text.get(p.byte_range()))
            .map(squeeze),
        _ => None,
    };
    push(
        out,
        text,
        name.byte_range(),
        after.as_deref(),
        kind,
        child,
        *place,
    );
    let label = text.get(name.byte_range());
    let inner = Place {
        depth: place.depth + 1,
        container: label,
        local: place.local || matches!(kind, SymbolKind::Method | SymbolKind::Function),
    };
    match child.kind() {
        // Its declarations follow it in the file.
        "file_scoped_namespace_declaration" => {
            *place = inner;
            csharp_members(child, text, inner, out, limit - 1);
        }
        _ => {
            if let Some(body) = child.child_by_field_name("body") {
                csharp_members(body, text, inner, out, limit - 1);
            }
        }
    }
}

/// F#'s symbols, of a source file's or a signature file's tree.
pub(crate) fn walk_fsharp(root: Node<'_>, text: &str, out: &mut Vec<Symbol>) {
    fsharp_items(root, text, TOP, out, DEEPEST);
}

/// The declarations among `node`'s children (a file, a module, a
/// namespace).
fn fsharp_items<'t>(
    node: Node<'_>,
    text: &'t str,
    place: Place<'t>,
    out: &mut Vec<Symbol>,
    limit: usize,
) {
    if limit == 0 {
        return;
    }
    let mut cursor = node.walk();
    for child in node.named_children(&mut cursor) {
        fsharp_item(child, text, place, out, limit);
    }
}

fn fsharp_item<'t>(
    child: Node<'_>,
    text: &'t str,
    place: Place<'t>,
    out: &mut Vec<Symbol>,
    limit: usize,
) {
    match child.kind() {
        "named_module" | "namespace" => {
            let Some(name) = child.child_by_field_name("name") else {
                return;
            };
            push(
                out,
                text,
                name.byte_range(),
                None,
                SymbolKind::Module,
                child,
                place,
            );
            let inner = Place {
                depth: place.depth + 1,
                container: text.get(name.byte_range()),
                ..place
            };
            fsharp_items(child, text, inner, out, limit - 1);
        }
        "module_defn" => {
            let Some(name) = named(child).into_iter().find(|n| n.kind() == "identifier") else {
                return;
            };
            push(
                out,
                text,
                name.byte_range(),
                None,
                SymbolKind::Module,
                child,
                place,
            );
            let inner = Place {
                depth: place.depth + 1,
                container: text.get(name.byte_range()),
                ..place
            };
            fsharp_items(child, text, inner, out, limit - 1);
        }
        // A module's `let` (the last of a file's is a declaration, the
        // others an expression the next one is in).
        "declaration_expression" | "value_declaration" => {
            fsharp_items(child, text, place, out, limit - 1);
        }
        "function_or_value_defn" if !place.local => fsharp_let(child, text, place, out),
        // A signature file's `val`.
        "value_definition" => {
            if let Some(name) = named(child)
                .into_iter()
                .find(|n| n.kind() == "value_declaration_left")
                .and_then(first_identifier)
            {
                let ty = named(child)
                    .into_iter()
                    .find(|n| n.kind() == "curried_spec")
                    .and_then(|t| text.get(t.byte_range()))
                    .map(|t| format!(": {}", squeeze(t)));
                let kind = if ty.as_deref().is_some_and(|t| t.contains("->")) {
                    SymbolKind::Function
                } else {
                    SymbolKind::Variable
                };
                push(
                    out,
                    text,
                    name.byte_range(),
                    ty.as_deref(),
                    kind,
                    child,
                    place,
                );
            }
        }
        "type_definition" => {
            let mut cursor = child.walk();
            for defn in child.named_children(&mut cursor) {
                fsharp_type(defn, text, place, out, limit);
            }
        }
        "exception_definition" => {
            if let Some(name) = child
                .child_by_field_name("exception_name")
                .and_then(|n| named(n).last().copied())
            {
                push(
                    out,
                    text,
                    name.byte_range(),
                    None,
                    SymbolKind::Class,
                    child,
                    place,
                );
            }
        }
        _ => {}
    }
}

/// The first identifier inside `node`, depth first.
fn first_identifier(node: Node<'_>) -> Option<Node<'_>> {
    if node.kind() == "identifier" {
        return Some(node);
    }
    let mut cursor = node.walk();
    let children: Vec<Node<'_>> = node.named_children(&mut cursor).collect();
    children.into_iter().find_map(first_identifier)
}

/// A module's `let`: a function with its arguments, or a value (each name
/// of a pattern's is not listed: only a single name's).
fn fsharp_let<'t>(defn: Node<'_>, text: &'t str, place: Place<'t>, out: &mut Vec<Symbol>) {
    let mut cursor = defn.walk();
    let Some(left) = defn.named_children(&mut cursor).find(|n| {
        matches!(
            n.kind(),
            "function_declaration_left" | "value_declaration_left"
        )
    }) else {
        return;
    };
    if left.kind() == "function_declaration_left" {
        let Some(name) = left.named_child(0).filter(|n| n.kind() == "identifier") else {
            return;
        };
        let arguments = named(left)
            .into_iter()
            .find(|n| n.kind() == "argument_patterns")
            .and_then(|a| text.get(a.byte_range()))
            .map(|a| format!(" {}", squeeze(a)));
        push(
            out,
            text,
            name.byte_range(),
            arguments.as_deref(),
            SymbolKind::Function,
            defn,
            place,
        );
        return;
    }
    // A value: a single name, else nothing.
    let pattern = left.named_children(&mut left.walk()).last();
    let Some(name) = pattern
        .filter(|p| p.kind() == "identifier_pattern")
        .and_then(|p| p.named_child(0))
        .filter(|n| n.kind() == "long_identifier_or_op")
        .and_then(|n| n.named_child(0))
        .filter(|n| n.kind() == "identifier")
    else {
        return;
    };
    let literal = defn
        .prev_named_sibling()
        .is_some_and(|a| a.kind() == "attributes" && text[a.byte_range()].contains("Literal"));
    let kind = if literal {
        SymbolKind::Constant
    } else {
        SymbolKind::Variable
    };
    push(out, text, name.byte_range(), None, kind, defn, place);
}

/// A type's row and its members: a union's cases, a record's fields, a
/// class's or an interface's members.
fn fsharp_type<'t>(
    defn: Node<'_>,
    text: &'t str,
    place: Place<'t>,
    out: &mut Vec<Symbol>,
    limit: usize,
) {
    let kind = match defn.kind() {
        "union_type_defn" => SymbolKind::Enum,
        "enum_type_defn" => SymbolKind::Enum,
        "record_type_defn" => SymbolKind::Struct,
        "anon_type_defn"
        | "class_type_defn"
        | "interface_type_defn"
        | "delegate_type_defn"
        | "type_extension" => SymbolKind::Class,
        "type_abbrev_defn" => SymbolKind::Type,
        _ => return,
    };
    // A generic type's name is a long identifier (`Box<'T>`).
    let Some(name) = defn
        .named_child(0)
        .filter(|n| n.kind() == "type_name")
        .and_then(|n| n.child_by_field_name("type_name"))
        .map(|n| match n.kind() {
            "long_identifier" => named(n).last().copied().unwrap_or(n),
            _ => n,
        })
    else {
        return;
    };
    let after = named(defn)
        .into_iter()
        .find(|n| n.kind() == "primary_constr_args")
        .and_then(|a| text.get(a.byte_range()))
        .map(squeeze);
    // An interface is a type whose members are all abstract.
    push(
        out,
        text,
        name.byte_range(),
        after.as_deref(),
        kind,
        defn,
        place,
    );
    let at = out.len() - 1;
    let inner = Place {
        depth: place.depth + 1,
        container: text.get(name.byte_range()),
        ..place
    };
    let before = out.len();
    fsharp_members(defn, text, inner, out, limit - 1);
    let members = &out[before..];
    if kind == SymbolKind::Class
        && !members.is_empty()
        && members
            .iter()
            .all(|m| m.kind == SymbolKind::Method && m.signature.contains(':'))
        && text[defn.byte_range()].contains("abstract")
        && !text[defn.byte_range()].contains("default")
        && after.is_none()
    {
        out[at].kind = SymbolKind::Trait;
    }
}

/// The members inside a type's definition.
fn fsharp_members<'t>(
    node: Node<'_>,
    text: &'t str,
    place: Place<'t>,
    out: &mut Vec<Symbol>,
    limit: usize,
) {
    if limit == 0 {
        return;
    }
    let mut cursor = node.walk();
    for child in node.named_children(&mut cursor) {
        match child.kind() {
            "union_type_case" | "enum_type_case" => {
                if let Some(name) = child.named_child(0).filter(|n| n.kind() == "identifier") {
                    push(
                        out,
                        text,
                        name.byte_range(),
                        None,
                        SymbolKind::Variant,
                        child,
                        place,
                    );
                }
            }
            "record_field" => {
                if let Some(name) = child.named_child(0).filter(|n| n.kind() == "identifier") {
                    let ty = child
                        .named_child(1)
                        .and_then(|t| text.get(t.byte_range()))
                        .map(|t| format!(": {}", squeeze(t)));
                    push(
                        out,
                        text,
                        name.byte_range(),
                        ty.as_deref(),
                        SymbolKind::Field,
                        child,
                        place,
                    );
                }
            }
            "member_defn" => fsharp_member(child, text, place, out),
            "union_type_cases"
            | "record_fields"
            | "type_extension_elements"
            | "enum_type_cases"
            | "interface_implementation" => fsharp_members(child, text, place, out, limit - 1),
            _ => {}
        }
    }
}

/// A member: a method (with arguments, or an abstract one's signature), a
/// property, an auto-property.
fn fsharp_member<'t>(member: Node<'_>, text: &'t str, place: Place<'t>, out: &mut Vec<Symbol>) {
    let mut cursor = member.walk();
    for part in member.named_children(&mut cursor) {
        match part.kind() {
            "method_or_prop_defn" => {
                let Some(name) = part.child_by_field_name("name").and_then(|n| {
                    n.child_by_field_name("method")
                        .or_else(|| n.named_child(0).filter(|i| i.kind() == "identifier"))
                }) else {
                    continue;
                };
                let args = part
                    .child_by_field_name("args")
                    .and_then(|a| text.get(a.byte_range()))
                    .map(squeeze);
                let kind = if args.is_some() {
                    SymbolKind::Method
                } else {
                    SymbolKind::Key
                };
                push(
                    out,
                    text,
                    name.byte_range(),
                    args.as_deref(),
                    kind,
                    member,
                    place,
                );
            }
            "member_signature" => {
                let Some(name) = part.named_child(0).filter(|n| n.kind() == "identifier") else {
                    continue;
                };
                let ty = part
                    .named_child(1)
                    .and_then(|t| text.get(t.byte_range()))
                    .map(|t| format!(": {}", squeeze(t)));
                let kind = if ty.as_deref().is_some_and(|t| t.contains("->")) {
                    SymbolKind::Method
                } else {
                    SymbolKind::Key
                };
                push(
                    out,
                    text,
                    name.byte_range(),
                    ty.as_deref(),
                    kind,
                    member,
                    place,
                );
            }
            "property_or_ident" => {
                if let Some(name) = part.named_child(0).filter(|n| n.kind() == "identifier") {
                    push(
                        out,
                        text,
                        name.byte_range(),
                        None,
                        SymbolKind::Key,
                        member,
                        place,
                    );
                }
            }
            _ => {}
        }
    }
}

/// Razor's injections: its markup's elements are HTML, one layer over
/// all of them, their tags' tokens in it and their Razor expressions and
/// attributes left out (the host's; `weep.named-children`).
pub(crate) const RAZOR_INJECTIONS: &str = r#"
((element) @injection.content
 (#set! injection.language "html")
 (#set! weep.named-children)
 (#set! injection.combined))
"#;

/// Razor's own words over C#'s colours (estimates: Fleet's file was not
/// shown a Razor file): a directive (`@page`, `@using`, `@inject`,
/// `@code`) and a transition (`@if`, `@foreach`, `@`) as `metadata`,
/// as the C# preprocessor's are; `@* *@` and `<!-- -->` comments; a
/// Razor attribute (`@onclick="…"`) as an HTML attribute, its `@` a
/// directive's, its value's quotes an HTML value's. The elements are
/// HTML's own colours, from their layer.
pub(crate) const RAZOR_HIGHLIGHTS: &str = r#"
[
  (razor_comment)
  (html_comment)
] @comment

[
  "at_page"
  "at_using"
  "at_model"
  "at_rendermode"
  "at_inject"
  "at_implements"
  "at_layout"
  "at_inherits"
  "at_attribute"
  "at_typeparam"
  "at_namespace"
  "at_preservewhitespace"
  "at_block"
  "at_at_escape"
  "at_colon_transition"
  "at_addtaghelper"
  "at_removetaghelper"
  "at_taghelperprefix"
  "at_lock"
  "at_section"
  "at_if"
  "at_switch"
  "at_for"
  "at_foreach"
  "at_while"
  "at_do"
  "at_try"
  "at_implicit"
  "at_explicit"
] @attribute

(razor_html_attribute (razor_attribute_name) @attribute.html)
(razor_attribute_name "@" @attribute)
(razor_attribute_value "\"" @string.html)
"#;

/// Razor's highlight query: C#'s patterns that Razor's grammar has the
/// nodes for (it extends an earlier C# grammar: no documentation comments,
/// fewer of the newest forms), each word of an alternation kept where the
/// grammar has it, then Razor's own.
pub(crate) fn razor_highlights() -> String {
    let grammar: tree_sitter::Language = tree_sitter_razor_modern::LANGUAGE.into();
    format!(
        "{}\n{RAZOR_HIGHLIGHTS}",
        fitted(CSHARP_HIGHLIGHTS, &grammar)
    )
}

/// The top-level patterns of `query` that compile for `grammar`; an
/// alternation that does not is kept with the items that do.
fn fitted(query: &str, grammar: &tree_sitter::Language) -> String {
    let compiles = |text: &str| tree_sitter::Query::new(grammar, text).is_ok();
    let mut out = String::new();
    for pattern in top_level(query) {
        if compiles(pattern) {
            out.push_str(pattern);
            out.push('\n');
            continue;
        }
        let Some((items, capture)) = pattern
            .strip_prefix('[')
            .and_then(|rest| rest.rsplit_once(']'))
        else {
            continue;
        };
        let kept: Vec<&str> = top_level(items)
            .filter(|item| compiles(&format!("{item} @x")))
            .collect();
        if !kept.is_empty() {
            out.push_str(&format!("[\n  {}\n]{capture}\n", kept.join("\n  ")));
        }
    }
    out
}

/// The top-level items of a query's text: each parenthesised or bracketed
/// group with what follows it on its line (captures, a quantifier), or a
/// lone string; comments left out.
fn top_level(text: &str) -> impl Iterator<Item = &str> {
    let bytes = text.as_bytes();
    let mut items = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b';' => {
                while i < bytes.len() && bytes[i] != b'\n' {
                    i += 1;
                }
            }
            b'(' | b'[' | b'"' => {
                let start = i;
                let mut depth = 0i32;
                loop {
                    match bytes[i] {
                        b'"' => {
                            i += 1;
                            while i < bytes.len() && bytes[i] != b'"' {
                                if bytes[i] == b'\\' {
                                    i += 1;
                                }
                                i += 1;
                            }
                        }
                        b'(' | b'[' => depth += 1,
                        b')' | b']' => depth -= 1,
                        _ => {}
                    }
                    i += 1;
                    if depth <= 0 || i >= bytes.len() {
                        break;
                    }
                }
                // What follows on the line: `@capture`, `?`, `*`.
                while i < bytes.len()
                    && bytes[i] != b'\n'
                    && !matches!(bytes[i], b'(' | b'[' | b'"')
                {
                    i += 1;
                }
                items.push(text[start..i].trim_end());
            }
            _ => i += 1,
        }
    }
    items.into_iter()
}

/// The indenter's step after an F# line ([`crate::indent::after_line`]):
/// one level deeper after a line whose code ends in `=`, `->` or `<-`
/// (a binding's or a type's head, a match arm, an assignment going on
/// below) or in a word that opens a block; the line's own indentation
/// otherwise, and inside a string or a comment left open.
pub(crate) fn fsharp_step_after(line: &str) -> Step {
    let mut code = String::new();
    let mut chars = line.chars().peekable();
    let mut in_string = false;
    while let Some(c) = chars.next() {
        if in_string {
            match c {
                '\\' => {
                    chars.next();
                }
                '"' => in_string = false,
                _ => {}
            }
            code.push(' ');
            continue;
        }
        match c {
            '"' => {
                in_string = true;
                code.push(' ');
            }
            '/' if chars.peek() == Some(&'/') => break,
            '(' if chars.peek() == Some(&'*') => {
                // A comment closed on the line is left out; one left open
                // leaves the line as it is.
                chars.next();
                let mut closed = false;
                while let Some(c) = chars.next() {
                    if c == '*' && chars.peek() == Some(&')') {
                        chars.next();
                        closed = true;
                        break;
                    }
                }
                if !closed {
                    return Step::Same;
                }
            }
            c => code.push(c),
        }
    }
    if in_string {
        return Step::Same;
    }
    let code = code.trim_end();
    if code.ends_with("->") || code.ends_with("<-") {
        return Step::Deeper;
    }
    if code.ends_with('=') && !code.ends_with("<=") && !code.ends_with(">=") {
        return Step::Deeper;
    }
    let last = code
        .rsplit(|c: char| !(c.is_alphanumeric() || c == '_' || c == '!'))
        .next()
        .unwrap_or("");
    let opens = matches!(
        last,
        "then" | "else" | "do" | "do!" | "with" | "try" | "finally" | "function" | "begin" | "lazy"
    );
    if opens {
        Step::Deeper
    } else {
        Step::Same
    }
}
