//! Java's and Kotlin's own (the Java and Kotlin pack, `docs/java.md`, rung
//! 0), with Groovy for Gradle's scripts and `.properties` files: their
//! colours, their symbols, and Java's declarations that take part in
//! inheritance.
//!
//! The symbols, as the IDEs' structure of a file lists them (Fleet 1.48's
//! Symbols tool on these files is unprobed; each choice an estimate):
//!
//! - Java: a class is a class, an interface and an annotation type a trait
//!   (the interface's icon), an enum an enum with its constants, a record a
//!   struct written with its components; under each its fields (`name:
//!   Type`; a `static final` one a constant), constructors and methods
//!   (`name(parameters): Type`), and the types declared inside it.
//! - Kotlin: a class or an object is a class, an interface a trait, an
//!   enum class an enum with its entries; a primary constructor's `val` and
//!   `var` parameters are its first fields; properties are fields (a
//!   `const val` a constant), functions methods; a companion object's
//!   members stand with the class's own. At the file's level a function is
//!   a function, a property a variable or a constant, a type alias a type.
//! - A `.properties` file lists its keys; a Groovy script nothing.

use crate::relations::{Declaration, Role};
use crate::symbols::{Crumb, Shows, Symbol, SymbolKind};
use std::ops::Range;
use tree_sitter::Node;

/// Java's colours as Fleet 1.48 paints a `.java` file without its backend
/// (`docs/fleet-probe.md`, "Java and Kotlin: the colours of a file").
/// Fleet's text highlighting tells a name by its place:
///
/// - Every word of the language is a keyword, the primitive types, `this`,
///   `true`, `false` and `null` among them.
/// - A type's name where it is declared is `identifier.type`.
/// - A type where a declaration uses it (a field's, a variable's, a
///   parameter's, a result's, a type argument, a bound, a cast's, an
///   `instanceof`'s, a `catch`'s) and a type parameter are Fleet's
///   type-parameter colour; `var` reads as such a type. A type after
///   `new`, `extends`, `implements` or `throws` is the text's colour (its
///   own type arguments still coloured), as a type an expression names
///   (`Color.RED`, `System.out`).
/// - A method's or constructor's name where it is declared is the
///   declaration's (white, semi-bold), where it is called the call's; a
///   constructor called after `new` is the text's.
/// - A field's name where it is declared is `identifier.field`; an enum's
///   constant where declared the same in italics; where used, the text's.
/// - Parameters, variables, a record's components, packages and imports
///   are the text's colour.
/// - An annotation with its `@` is `metadata`; strings, text blocks and
///   characters strings whole (escapes too); numbers numbers.
/// - A `//` comment is `comment`, a `/* */` or `/** */` one `comment.doc`
///   (Fleet paints both block forms alike).
pub(crate) const JAVA_HIGHLIGHTS: &str = r#"
(identifier) @variable
(type_identifier) @type.value

[
  "abstract" "assert" "break" "byte" "case" "catch" "char" "class" "continue"
  "default" "do" "double" "else" "enum" "exports" "extends" "final" "finally"
  "float" "for" "if" "implements" "import" "instanceof" "int" "interface"
  "long" "module" "native" "new" "non-sealed" "open" "opens" "package"
  "permits" "private" "protected" "provides" "public" "record" "requires"
  "return" "sealed" "short" "static" "strictfp" "switch" "synchronized"
  "throw" "throws" "to" "transient" "transitive" "try" "uses" "volatile"
  "when" "while" "with" "yield" "@interface"
] @keyword

[(this) (super) (true) (false) (null_literal)] @keyword
[(integral_type) (floating_point_type) (boolean_type) (void_type)] @keyword

(superclass (type_identifier) @variable)
(superclass (generic_type (type_identifier) @variable))
(super_interfaces (type_list (type_identifier) @variable))
(super_interfaces (type_list (generic_type (type_identifier) @variable)))
(extends_interfaces (type_list (type_identifier) @variable))
(extends_interfaces (type_list (generic_type (type_identifier) @variable)))
(permits (type_list (type_identifier) @variable))
(throws (type_identifier) @variable)
(object_creation_expression type: (type_identifier) @variable)
(object_creation_expression type: (generic_type (type_identifier) @variable))

(class_declaration name: (identifier) @type)
(interface_declaration name: (identifier) @type)
(enum_declaration name: (identifier) @type)
(record_declaration name: (identifier) @type)
(annotation_type_declaration name: (identifier) @type)

(method_declaration name: (identifier) @function.declaration)
(constructor_declaration name: (identifier) @function.declaration)
(compact_constructor_declaration name: (identifier) @function.declaration)
(annotation_type_element_declaration name: (identifier) @function.declaration)
(method_invocation name: (identifier) @function)

(field_declaration declarator: (variable_declarator name: (identifier) @property))
(constant_declaration declarator: (variable_declarator name: (identifier) @property))
(enum_constant name: (identifier) @constant.enum)

(marker_annotation "@" @attribute name: (_) @attribute)
(annotation "@" @attribute name: (_) @attribute)

[(string_literal) (character_literal)] @string

[
  (decimal_integer_literal)
  (hex_integer_literal)
  (octal_integer_literal)
  (binary_integer_literal)
  (decimal_floating_point_literal)
  (hex_floating_point_literal)
] @number

[
  "!" "!=" "%" "%=" "&" "&&" "&=" "*" "*=" "+" "++" "+=" "-" "--" "-=" "->"
  "/" "/=" "<" "<<" "<<=" "<=" "=" "==" ">" ">=" ">>" ">>=" ">>>" ">>>=" "?"
  "^" "^=" "|" "|=" "||" "~" "::" "..."
] @operator

["(" ")" "[" "]" "{" "}"] @punctuation.bracket
["," "." ";" ":"] @punctuation.delimiter

(line_comment) @comment
(block_comment) @comment.documentation
"#;

/// Kotlin's colours as Fleet 1.48 paints a `.kt` file without its backend
/// (the same section of `docs/fleet-probe.md`):
///
/// - The language's words are keywords, the soft ones where they act as
///   such (`get`, `data`, `companion`, `init`), `this`, `true`, `false`,
///   `null`, and `as?` whole. Fleet leaves `catch` and `finally` the
///   text's colour; WEEP paints them as the other words, on purpose.
/// - Every type, where it is declared and where it is used, is
///   `identifier.type` (an extension's receiver, a supertype and its
///   constructor's call too); a type parameter where it is declared is
///   Fleet's type-parameter colour.
/// - A function's name where it is declared is the declaration's; a call's
///   name the call's, a constructor's call among them (`Square(2.5)`).
/// - A property of a class, an object or the file where it is declared is
///   `identifier.field`, an enum's entry the same in italics; a local
///   `val`, a parameter and a constructor's property are the text's.
/// - An annotation with its `@` is `metadata`.
/// - Strings and characters are strings; an escape and a template's `$`,
///   `${` and `}` are `string.escape`, the template's expression code.
/// - Comments as Java's.
///
/// What a query cannot give: a label's `@` (Fleet paints it as `metadata`
/// and the label's name as text; the grammar has one node for a label
/// with its `@`, left the text's, and one token for `this@` and
/// `continue@`, keywords whole); a short template (`$name`), which the
/// grammar reads as the string's text; and a `.kts` script's top-level
/// `val`, which Fleet leaves the text's colour (here a property's, as in
/// a `.kt` file).
pub(crate) const KOTLIN_HIGHLIGHTS: &str = r#"
(identifier) @variable

[
  "abstract" "actual" "annotation" "as" "as?" "by" "catch" "class" "companion"
  "const" "constructor" "crossinline" "data" "delegate" "do" "dynamic" "else"
  "enum" "expect" "external" "field" "file" "final" "finally" "for" "fun"
  "get" "if" "import" "in" "!in" "infix" "init" "inline" "inner" "interface"
  "internal" "is" "!is" "lateinit" "noinline" "object" "open" "operator"
  "out" "override" "package" "param" "private" "property" "protected"
  "public" "receiver" "return" "return@" "sealed" "set" "setparam" "super"
  "super@" "suspend" "tailrec" "this" "this@" "throw" "try" "typealias" "val"
  "value" "var" "vararg" "when" "where" "while"
] @keyword

((identifier) @keyword
  (#match? @keyword "^(true|false|null|break|continue)$"))

(user_type (identifier) @type)
(type_parameter (identifier) @type.value)
(class_declaration name: (identifier) @type)
(object_declaration name: (identifier) @type)
(type_alias type: (identifier) @type)

(function_declaration name: (identifier) @function.declaration)
(call_expression (identifier) @function)
(call_expression (navigation_expression (identifier) @function .))

(source_file (property_declaration (variable_declaration (identifier) @property)))
(class_body (property_declaration (variable_declaration (identifier) @property)))
(enum_entry (identifier) @constant.enum)

(annotation "@" @attribute)
(annotation (user_type (identifier) @attribute))
(annotation (constructor_invocation (user_type (identifier) @attribute)))
(file_annotation "@" @attribute)

[(string_literal) (multiline_string_literal) (character_literal)] @string
(escape_sequence) @escape

[(number_literal) (float_literal)] @number

[
  "!" "!!" "!=" "!==" "%" "%=" "&&" "*" "*=" "+" "++" "+=" "-" "--" "-=" "->"
  ".." "..<" "/" "/=" "::" "<" "<=" "=" "==" "===" ">" ">=" "?" "?." "?:" "||"
] @operator

["(" ")" "[" "]" "{" "}"] @punctuation.bracket
["," "." ";" ":"] @punctuation.delimiter

(line_comment) @comment
(block_comment) @comment.documentation

; A template's marks, after the brackets' pattern, which its `}` also meets.
(interpolation ["${" "}"] @escape)
; `continue@loop` and `break@loop`: the grammar reads the word as a label.
((label) @keyword
  (#match? @keyword "^(continue|break)@$"))
"#;

/// Groovy as Fleet 1.48 paints a `build.gradle` ("Groovy" in its status
/// bar): comments, strings and numbers; `def`, `if`, `return`, `true`,
/// `null` and the other words as keywords; a call's name where the call is
/// written with parentheses (`mavenCentral()`, `platform(…)`, `hello(type:
/// Exec)`) or is a name before a closure (`plugins {`, `doLast {`) in the
/// call's colour, a command's name before its argument (`id 'java'`,
/// `implementation '…'`, `println "…"`) the text's; a string's `$name` and
/// `${…}` the text's colour, numbers inside coloured. Estimates (Fleet's
/// file did not show them): a class's name `identifier.type`, a declared
/// function's name the declaration's, an annotation `metadata`.
pub(crate) const GROOVY_HIGHLIGHTS: &str = r#"
(identifier) @variable

[
  "as" "assert" "case" "catch" "class" "def" "default" "do" "else" "extends"
  "final" "finally" "for" "if" "import" "in" "instanceof" "!in" "!instanceof"
  "interface" "new" "package" "private" "protected" "public" "return"
  "static" "switch" "synchronized" "this" "try" "while" "@interface"
  "boolean" "char" "double" "float" "int" "long" "short" "void"
] @keyword

[(boolean_literal) (null) (break) (continue) (builtintype)] @keyword

(function_call function: (identifier) @function)
(function_call function: (dotted_identifier (identifier) @function .))
(juxt_function_call
  function: (identifier) @function
  args: (argument_list . (closure) .))

(class_definition name: (identifier) @type)
(function_definition function: (identifier) @function.declaration)
(function_declaration function: (identifier) @function.declaration)
(annotation) @attribute

(string) @string
(interpolation) @embedded
(number_literal) @number

["(" ")" "[" "]" "{" "}"] @punctuation.bracket
["," "." ";" ":"] @punctuation.delimiter

(comment) @comment
(groovy_doc) @comment.documentation
"#;

/// A `.properties` file as Fleet 1.48 paints it ("Properties"): a key in
/// the keyword's colour, a `#` comment a comment, the value the text's.
/// Fleet's highlighting leaves a `!` comment and a key before `:` the
/// text's colour; WEEP paints both as the format defines them.
pub(crate) const PROPERTIES_HIGHLIGHTS: &str = r#"
(comment) @comment
(key) @keyword
"#;

/// How deep the walks follow nested declarations.
const DEEPEST: usize = 64;

// ---- Java's symbols --------------------------------------------------------------------

/// The symbols of a Java file (the module's doc above).
pub(crate) fn walk_java(root: Node<'_>, text: &str, out: &mut Vec<Symbol>) {
    java_members(root, text, 0, None, out, DEEPEST);
}

fn java_members(
    body: Node<'_>,
    text: &str,
    depth: usize,
    owner: Option<&str>,
    out: &mut Vec<Symbol>,
    limit: usize,
) {
    if limit == 0 {
        return;
    }
    let mut cursor = body.walk();
    for child in body.named_children(&mut cursor) {
        match child.kind() {
            "class_declaration" => java_type(child, SymbolKind::Class, text, depth, out, limit),
            "interface_declaration" | "annotation_type_declaration" => {
                java_type(child, SymbolKind::Trait, text, depth, out, limit)
            }
            "enum_declaration" => java_type(child, SymbolKind::Enum, text, depth, out, limit),
            "record_declaration" => java_type(child, SymbolKind::Struct, text, depth, out, limit),
            "enum_constant" => {
                if let Some(name) = child.child_by_field_name("name") {
                    let range = name.byte_range();
                    push(
                        out,
                        text,
                        range,
                        "",
                        SymbolKind::Variant,
                        child,
                        depth,
                        owner,
                    );
                }
            }
            "enum_body_declarations" => java_members(child, text, depth, owner, out, limit),
            "method_declaration" | "annotation_type_element_declaration" => {
                let Some(name) = child.child_by_field_name("name") else {
                    continue;
                };
                let mut after = part(child, "parameters", text).unwrap_or_else(|| "()".into());
                if let Some(result) = part(child, "type", text) {
                    after.push_str(": ");
                    after.push_str(&result);
                }
                // A method at the file's level (Java 25's compact source
                // files) is a function.
                let kind = if owner.is_some() {
                    SymbolKind::Method
                } else {
                    SymbolKind::Function
                };
                push(
                    out,
                    text,
                    name.byte_range(),
                    &after,
                    kind,
                    child,
                    depth,
                    owner,
                );
            }
            "constructor_declaration" | "compact_constructor_declaration" => {
                let Some(name) = child.child_by_field_name("name") else {
                    continue;
                };
                let after = part(child, "parameters", text).unwrap_or_default();
                let kind = SymbolKind::Method;
                push(
                    out,
                    text,
                    name.byte_range(),
                    &after,
                    kind,
                    child,
                    depth,
                    owner,
                );
            }
            "field_declaration" | "constant_declaration" => {
                let typed = part(child, "type", text)
                    .map(|t| format!(": {t}"))
                    .unwrap_or_default();
                let constant = child.kind() == "constant_declaration"
                    || modifiers_of(child, text).is_some_and(|m| {
                        let words: Vec<&str> = m.split_whitespace().collect();
                        words.contains(&"static") && words.contains(&"final")
                    });
                let kind = if constant {
                    SymbolKind::Constant
                } else {
                    SymbolKind::Field
                };
                let mut names = child.walk();
                for declarator in child.children_by_field_name("declarator", &mut names) {
                    if let Some(name) = declarator.child_by_field_name("name") {
                        push(
                            out,
                            text,
                            name.byte_range(),
                            &typed,
                            kind,
                            child,
                            depth,
                            owner,
                        );
                    }
                }
            }
            _ => {}
        }
    }
}

fn java_type(
    node: Node<'_>,
    kind: SymbolKind,
    text: &str,
    depth: usize,
    out: &mut Vec<Symbol>,
    limit: usize,
) {
    let Some(name) = node.child_by_field_name("name") else {
        return;
    };
    let Some(label) = text.get(name.byte_range()) else {
        return;
    };
    let mut after = part(node, "type_parameters", text).unwrap_or_default();
    if kind == SymbolKind::Struct {
        // A record with its components.
        after.push_str(&part(node, "parameters", text).unwrap_or_default());
    }
    push(
        out,
        text,
        name.byte_range(),
        &after,
        kind,
        node,
        depth,
        None,
    );
    if let Some(body) = node.child_by_field_name("body") {
        java_members(body, text, depth + 1, Some(label), out, limit - 1);
    }
}

/// The text of a declaration's `modifiers` node.
fn modifiers_of<'t>(node: Node<'_>, text: &'t str) -> Option<&'t str> {
    let mut cursor = node.walk();
    let found = node
        .named_children(&mut cursor)
        .find(|c| c.kind() == "modifiers")?;
    text.get(found.byte_range())
}

// ---- Kotlin's symbols ------------------------------------------------------------------

/// The symbols of a Kotlin file (the module's doc above).
pub(crate) fn walk_kotlin(root: Node<'_>, text: &str, out: &mut Vec<Symbol>) {
    kotlin_members(root, text, 0, None, out, DEEPEST);
}

fn kotlin_members(
    body: Node<'_>,
    text: &str,
    depth: usize,
    owner: Option<&str>,
    out: &mut Vec<Symbol>,
    limit: usize,
) {
    if limit == 0 {
        return;
    }
    let mut cursor = body.walk();
    for child in body.named_children(&mut cursor) {
        match child.kind() {
            "class_declaration" | "object_declaration" => {
                kotlin_type(child, text, depth, out, limit)
            }
            "companion_object" => {
                if let Some(inner) = first_named(child, "class_body") {
                    kotlin_members(inner, text, depth, owner, out, limit);
                }
            }
            "enum_entry" => {
                if let Some(name) = first_named(child, "identifier") {
                    let range = name.byte_range();
                    push(
                        out,
                        text,
                        range,
                        "",
                        SymbolKind::Variant,
                        child,
                        depth,
                        owner,
                    );
                }
            }
            "function_declaration" => {
                let Some(name) = child.child_by_field_name("name") else {
                    continue;
                };
                let mut after = first_named(child, "function_value_parameters")
                    .and_then(|p| text.get(p.byte_range()))
                    .map(squeeze)
                    .unwrap_or_else(|| "()".into());
                if let Some(result) = kotlin_result(child, text) {
                    after.push_str(": ");
                    after.push_str(&result);
                }
                let kind = if owner.is_some() {
                    SymbolKind::Method
                } else {
                    SymbolKind::Function
                };
                push(
                    out,
                    text,
                    name.byte_range(),
                    &after,
                    kind,
                    child,
                    depth,
                    owner,
                );
            }
            "property_declaration" => {
                let constant = modifiers_of(child, text)
                    .is_some_and(|m| m.split_whitespace().any(|w| w == "const"));
                let kind = match (constant, owner.is_some()) {
                    (true, _) => SymbolKind::Constant,
                    (false, true) => SymbolKind::Field,
                    (false, false) => SymbolKind::Variable,
                };
                let mut inner = child.walk();
                for declaration in child.named_children(&mut inner) {
                    if declaration.kind() != "variable_declaration" {
                        continue;
                    }
                    let Some(name) = first_named(declaration, "identifier") else {
                        continue;
                    };
                    let typed = text
                        .get(name.end_byte()..declaration.end_byte())
                        .map(|t| squeeze(t).replace(" :", ":"))
                        .unwrap_or_default();
                    push(
                        out,
                        text,
                        name.byte_range(),
                        &typed,
                        kind,
                        child,
                        depth,
                        owner,
                    );
                }
            }
            "type_alias" => {
                if let Some(name) = child.child_by_field_name("type") {
                    let range = name.byte_range();
                    push(out, text, range, "", SymbolKind::Type, child, depth, owner);
                }
            }
            _ => {}
        }
    }
}

/// A function's result as written: the type after its parameters' `:`.
fn kotlin_result(function: Node<'_>, text: &str) -> Option<String> {
    let parameters = first_named(function, "function_value_parameters")?;
    let mut cursor = function.walk();
    let found = function
        .named_children(&mut cursor)
        .filter(|c| c.start_byte() >= parameters.end_byte())
        .find(|c| {
            matches!(
                c.kind(),
                "user_type"
                    | "nullable_type"
                    | "function_type"
                    | "parenthesized_type"
                    | "dynamic"
                    | "non_nullable_type"
            )
        })?;
    text.get(found.byte_range()).map(squeeze)
}

fn kotlin_type(node: Node<'_>, text: &str, depth: usize, out: &mut Vec<Symbol>, limit: usize) {
    let Some(name) = node.child_by_field_name("name") else {
        return;
    };
    let Some(label) = text.get(name.byte_range()) else {
        return;
    };
    let mut cursor = node.walk();
    let interface = node.children(&mut cursor).any(|c| c.kind() == "interface");
    let enumeration =
        modifiers_of(node, text).is_some_and(|m| m.split_whitespace().any(|w| w == "enum"));
    let kind = if interface {
        SymbolKind::Trait
    } else if enumeration {
        SymbolKind::Enum
    } else {
        SymbolKind::Class
    };
    let after = first_named(node, "type_parameters")
        .and_then(|p| text.get(p.byte_range()))
        .map(squeeze)
        .unwrap_or_default();
    push(
        out,
        text,
        name.byte_range(),
        &after,
        kind,
        node,
        depth,
        None,
    );
    // A primary constructor's `val` and `var` parameters are properties.
    if let Some(parameters) =
        first_named(node, "primary_constructor").and_then(|p| first_named(p, "class_parameters"))
    {
        let mut inner = parameters.walk();
        for parameter in parameters.named_children(&mut inner) {
            let mut tokens = parameter.walk();
            let property = parameter
                .children(&mut tokens)
                .any(|c| matches!(c.kind(), "val" | "var"));
            let Some(name) = first_named(parameter, "identifier").filter(|_| property) else {
                continue;
            };
            let typed = text
                .get(name.end_byte()..parameter.end_byte())
                .map(|t| squeeze(t).replace(" :", ":"))
                .unwrap_or_default();
            let typed = typed.split(" = ").next().unwrap_or_default().to_string();
            let kind = SymbolKind::Field;
            push(
                out,
                text,
                name.byte_range(),
                &typed,
                kind,
                parameter,
                depth + 1,
                Some(label),
            );
        }
    }
    let body = first_named(node, "class_body").or_else(|| first_named(node, "enum_class_body"));
    if let Some(body) = body {
        kotlin_members(body, text, depth + 1, Some(label), out, limit - 1);
    }
}

// ---- A properties file's keys ----------------------------------------------------------

/// The keys of a `.properties` file, in the file's order.
pub(crate) fn walk_properties(root: Node<'_>, text: &str, out: &mut Vec<Symbol>) {
    let mut cursor = root.walk();
    for property in root.named_children(&mut cursor) {
        if property.kind() != "property" {
            continue;
        }
        if let Some(key) = first_named(property, "key") {
            push(
                out,
                text,
                key.byte_range(),
                "",
                SymbolKind::Key,
                property,
                0,
                None,
            );
        }
    }
}

/// A node whose braces are not its first and last children (Kotlin's
/// `when (x) {` … `}`) over several rows: from its `{` to its `}`.
pub(crate) fn braces_fold(node: Node<'_>) -> Option<crate::Fold> {
    let mut cursor = node.walk();
    let children: Vec<Node> = node.children(&mut cursor).collect();
    let open = children.iter().find(|c| c.kind() == "{")?;
    let close = children.iter().rev().find(|c| c.kind() == "}")?;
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

// ---- Shared ----------------------------------------------------------------------------

/// A declaration's field as written, on one line.
fn part(node: Node<'_>, field: &str, text: &str) -> Option<String> {
    node.child_by_field_name(field)
        .and_then(|p| text.get(p.byte_range()))
        .map(squeeze)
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

// ---- Inheritance (Java) ----------------------------------------------------------------

/// Java's declarations that take part in inheritance: every class,
/// interface, enum and record is a type others may extend or implement; an
/// interface's methods are its members (one with a `default` body
/// concrete); a method of a type that names a superclass or interfaces is
/// inheriting, and a class's method that is not `final`, in a class that
/// is not, a member a subclass may override (both, in a class that itself
/// inherits: 2026-12-24, when a real server showed the overridden mark
/// missing on such a one). Where the supertypes are asked: the Java
/// server's type hierarchy.
pub(crate) fn java_declarations(root: Node<'_>, text: &str, out: &mut Vec<Declaration>) {
    java_declared(root, text, out, DEEPEST);
}

fn java_declared(body: Node<'_>, text: &str, out: &mut Vec<Declaration>, limit: usize) {
    if limit == 0 {
        return;
    }
    let mut cursor = body.walk();
    for child in body.named_children(&mut cursor) {
        let kind = child.kind();
        if kind == "enum_body_declarations" {
            java_declared(child, text, out, limit);
            continue;
        }
        if !matches!(
            kind,
            "class_declaration"
                | "interface_declaration"
                | "enum_declaration"
                | "record_declaration"
        ) {
            continue;
        }
        let (Some(name), Some(inner)) = (
            child.child_by_field_name("name"),
            child.child_by_field_name("body"),
        ) else {
            continue;
        };
        out.push(Declaration {
            role: Role::Type,
            name: text.get(name.byte_range()).unwrap_or_default().to_string(),
            name_range: name.byte_range(),
            range: child.byte_range(),
            container: None,
            concrete: false,
            reach: Default::default(),
            parts: false,
        });
        let interface = kind == "interface_declaration";
        let sealed =
            modifiers_of(child, text).is_some_and(|m| m.split_whitespace().any(|w| w == "final"));
        let inherits = child.child_by_field_name("superclass").is_some()
            || child.child_by_field_name("interfaces").is_some()
            || first_named(child, "extends_interfaces").is_some()
            || matches!(kind, "enum_declaration" | "record_declaration");
        let mut members = inner.walk();
        let mut bodies = vec![inner];
        if let Some(more) = first_named(inner, "enum_body_declarations") {
            bodies.push(more);
        }
        for holder in bodies {
            for member in holder.named_children(&mut members) {
                if member.kind() != "method_declaration" {
                    continue;
                }
                let Some(method) = member.child_by_field_name("name") else {
                    continue;
                };
                let statics = modifiers_of(member, text).is_some_and(|m| {
                    m.split_whitespace()
                        .any(|w| w == "static" || w == "private")
                });
                if statics {
                    continue;
                }
                // A class's method may be overridden below it unless it
                // or the class is `final` (an enum's and a record's never).
                let overridable = interface
                    || (kind == "class_declaration"
                        && !sealed
                        && !modifiers_of(member, text)
                            .is_some_and(|m| m.split_whitespace().any(|w| w == "final")));
                let roles = [
                    overridable.then_some(Role::Member),
                    (inherits && !interface).then_some(Role::Inheriting),
                ];
                for role in roles.into_iter().flatten() {
                    out.push(Declaration {
                        role,
                        name: text
                            .get(method.byte_range())
                            .unwrap_or_default()
                            .to_string(),
                        name_range: method.byte_range(),
                        range: member.byte_range(),
                        container: Some(name.byte_range()),
                        concrete: member.child_by_field_name("body").is_some(),
                        reach: Default::default(),
                        parts: false,
                    });
                }
            }
        }
        java_declared(inner, text, out, limit - 1);
    }
}
