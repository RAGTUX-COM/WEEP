//! Python's own (the Python pack, `docs/roadmap.md`, "A language pack"):
//! its colours over the grammar's stock query, its symbols, the
//! declarations that take part in inheritance, its tests, the modules it
//! imports, and the line rules `complete-statement` and the indenter go
//! by.
//!
//! The symbols, as IntelliJ's Python structure lists them (Fleet 1.48's
//! Symbols tool on a Python file is unprobed; each choice an estimate):
//!
//! - A class is `C` and a function `f`, each by its name where it is
//!   defined (a decorated one's name, not its decorator's, its lines from
//!   the first decorator); `async def` is a function like any other. A
//!   function's row writes its parameters as written (`area(self)`), no
//!   return type, as JavaScript's and C's rows do.
//! - A function in a class body is a method (`m`), a class in one a class;
//!   one under `@property` (or `@cached_property`) is a property (`p`, the
//!   badge of a JavaScript object's property), its setter's and deleter's
//!   definitions the same name again, in no list but a crumb's.
//! - What a function's body defines (functions, classes) stands under it,
//!   found by the tool and Goto, no declaration for the readers that go by
//!   them (`Shows::FOUND`, as JavaScript's and Rust's nested items).
//! - A name assigned in the file is a variable (`v`), in a class body a
//!   field (`f`): its first assignment is its row, written with its
//!   annotation (`width: int`). Python has no constants, only the
//!   convention PEP 8 writes them in, so a name in upper case (`LIMIT`,
//!   `_MAX_SIZE`) is a constant, as C's `const` makes one: what the code
//!   says it means. `__all__` is the module's export list, no variable.
//!   The statements under an `if`, `try`, `with`, `for`, `while` or
//!   `match` at those levels define as much as the level's own (`try:
//!   import json` / `except: json = None`). A function's own names are
//!   its business: none is listed.
//! - `type Alias = …` is a type alias (`T`).

use crate::indent::Step;
use crate::relations::{Declaration, Role};
use crate::symbols::{Crumb, Shows, Symbol, SymbolKind};
use crate::testcalls::TestCall;
use std::ops::Range;
use tree_sitter::Node;

/// Python's colours as Fleet 1.48 paints them with Smart Mode off
/// (`docs/fleet-probe.md`, "Python: the colours of a file"), laid after
/// the grammar's stock query. The last pattern on a node wins, so every
/// name is first put back to the text's colour and then given what its
/// place makes it; `@plain` is a capture the table has no key for.
///
/// - A name is a name whatever its case (the stock query paints a
///   capitalised one as a type and an upper-case one as a constant): a
///   class's name where it is used, `LIMIT`, `ValueError` after `except`,
///   `self`, `cls`, a field read (`self.width`) and a builtin that is not
///   called are all the text's colour.
/// - A call's name is a call's, a class's (`Shape(1)`, `RuntimeError(…)`)
///   and a builtin's too; a function's name where it is defined is
///   `identifier.function.declaration`, a class's `identifier.type`.
/// - A name in an annotation is a type (`int`, `str`); a type alias
///   statement's names are not (Fleet paints `type Alias = list[int]` as
///   plain text).
/// - A parameter is `identifier.parameter`, the text's colour in Fleet's
///   themes.
/// - `True`, `False`, `None`, `and`, `or`, `not`, `in`, `is` are keywords.
/// - A decorator's name is `metadata` (its `@` is not painted); its
///   arguments are code.
/// - A docstring (a module's, a class's, a function's first statement) is
///   `comment.doc`. A bytes literal is `metadata` with its escapes
///   `string.escape`; an f-string is a string whose `{` and `}` are
///   `string.formatItem` and whose expressions are code, its escapes and
///   its `!r` the string's own colour.
pub(crate) const HIGHLIGHTS: &str = r#"
(identifier) @variable
[(none) (true) (false)] @keyword
["and" "in" "is" "not" "or" "is not" "not in"] @keyword

(call
  function: (identifier) @function)
(call
  function: (attribute
    attribute: (identifier) @function))
(function_definition
  name: (identifier) @function.declaration)
(class_definition
  name: (identifier) @type)

(parameters (identifier) @variable.parameter)
(parameters (list_splat_pattern (identifier) @variable.parameter))
(parameters (dictionary_splat_pattern (identifier) @variable.parameter))
(default_parameter name: (identifier) @variable.parameter)
(typed_parameter (identifier) @variable.parameter)
(typed_parameter (list_splat_pattern (identifier) @variable.parameter))
(typed_parameter (dictionary_splat_pattern (identifier) @variable.parameter))
(typed_default_parameter name: (identifier) @variable.parameter)
(lambda_parameters (identifier) @variable.parameter)

(type (identifier) @type)
(type (generic_type (identifier) @type))
(type_alias_statement (type (identifier) @variable))
(type_alias_statement (type (generic_type (identifier) @variable)))
(type_alias_statement
  (type (generic_type (type_parameter (type (identifier) @variable)))))
(type_alias_statement
  (type (generic_type (type_parameter (type (generic_type (identifier) @variable))))))

(decorator) @plain
(decorator (identifier) @attribute)
(decorator (attribute) @attribute)
(decorator (attribute (identifier) @attribute))
(decorator (attribute (attribute (identifier) @attribute)))
(decorator (attribute (attribute (attribute (identifier) @attribute))))
(decorator (call function: (identifier) @attribute))
(decorator (call function: (attribute) @attribute))
(decorator (call function: (attribute (identifier) @attribute)))
(decorator (call function: (attribute (attribute (identifier) @attribute))))
(decorator (call function: (attribute (attribute (attribute (identifier) @attribute)))))

((string) @attribute
 (#match? @attribute "^([rR][bB]|[bB])"))
((string
  (string_start) @_start
  (string_content (escape_sequence) @string))
 (#match? @_start "^([rR][fF]|[fF])"))
(interpolation
  "{" @string.format
  "}" @string.format)
(interpolation (type_conversion) @string)
(interpolation (format_specifier) @string)

(module . (expression_statement (string) @comment.documentation))
(module . (expression_statement
  (string (string_content (escape_sequence) @comment.documentation))))
(class_definition
  body: (block . (expression_statement (string) @comment.documentation)))
(class_definition
  body: (block . (expression_statement
    (string (string_content (escape_sequence) @comment.documentation)))))
(function_definition
  body: (block . (expression_statement (string) @comment.documentation)))
(function_definition
  body: (block . (expression_statement
    (string (string_content (escape_sequence) @comment.documentation)))))
"#;

// ---- Symbols ---------------------------------------------------------------------------

/// What holds the statements being read.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Level {
    /// The file.
    Module,
    /// A class's body.
    Class,
    /// A function's body: only its definitions are read.
    Function,
}

#[derive(Clone, Copy)]
struct Place<'a> {
    depth: usize,
    container: Option<&'a str>,
    level: Level,
}

/// How deep the walk follows nested definitions.
const DEEPEST: usize = 200;

pub(crate) fn walk(root: Node<'_>, text: &str, out: &mut Vec<Symbol>) {
    let place = Place {
        depth: 0,
        container: None,
        level: Level::Module,
    };
    let mut names = Vec::new();
    statements(root, text, place, &mut names, out, DEEPEST);
}

/// The statements of `node` (a module or a block, or a compound statement
/// standing in one) at `place`. `names`: the variables this level has
/// listed already, so a name assigned again is its first row.
fn statements<'t>(
    node: Node<'_>,
    text: &'t str,
    place: Place<'t>,
    names: &mut Vec<&'t str>,
    out: &mut Vec<Symbol>,
    limit: usize,
) {
    if limit == 0 {
        return;
    }
    let mut cursor = node.walk();
    for child in node.named_children(&mut cursor) {
        match child.kind() {
            "function_definition" | "class_definition" => {
                definition(child, child, text, place, out, limit)
            }
            "decorated_definition" => {
                if let Some(definition_node) = child.child_by_field_name("definition") {
                    definition(definition_node, child, text, place, out, limit);
                }
            }
            "expression_statement" if place.level != Level::Function => {
                let mut cursor = child.walk();
                for assignment in child.named_children(&mut cursor) {
                    if assignment.kind() == "assignment" {
                        assigned(assignment, text, place, names, out);
                    }
                }
            }
            "type_alias_statement" if place.level != Level::Function => {
                let name = child
                    .child_by_field_name("left")
                    .and_then(|t| t.named_child(0))
                    .filter(|n| n.kind() == "identifier");
                if let Some(name) = name {
                    push(
                        out,
                        text,
                        name.byte_range(),
                        None,
                        SymbolKind::Type,
                        child,
                        place,
                    );
                }
            }
            // A compound statement's blocks are its level's own.
            "if_statement"
            | "elif_clause"
            | "else_clause"
            | "try_statement"
            | "except_clause"
            | "except_group_clause"
            | "finally_clause"
            | "with_statement"
            | "for_statement"
            | "while_statement"
            | "match_statement"
            | "case_clause"
            | "block" => statements(child, text, place, names, out, limit - 1),
            _ => {}
        }
    }
}

/// A function's or a class's row (`item` its whole, decorators included),
/// then what its body defines.
fn definition<'t>(
    node: Node<'_>,
    item: Node<'_>,
    text: &'t str,
    place: Place<'t>,
    out: &mut Vec<Symbol>,
    limit: usize,
) {
    let Some(name) = node.child_by_field_name("name") else {
        return;
    };
    let Some(label) = text.get(name.byte_range()) else {
        return;
    };
    let class = node.kind() == "class_definition";
    let decorators = decorator_names(item, text);
    let property = decorators
        .iter()
        .any(|d| matches!(last_part(d), "property" | "cached_property"));
    let accessor = decorators
        .iter()
        .any(|d| d.ends_with(".setter") || d.ends_with(".deleter"));
    let kind = match (class, place.level) {
        (true, _) => SymbolKind::Class,
        (false, Level::Class) if property || accessor => SymbolKind::Key,
        (false, Level::Class) => SymbolKind::Method,
        (false, _) => SymbolKind::Function,
    };
    let parameters = (!class && kind != SymbolKind::Key)
        .then(|| node.child_by_field_name("parameters"))
        .flatten()
        .and_then(|p| text.get(p.byte_range()))
        .map(squeeze);
    push(
        out,
        text,
        name.byte_range(),
        parameters.as_deref(),
        kind,
        item,
        place,
    );
    let last = out.len() - 1;
    if accessor {
        // A property's setter is the property again: its getter's row.
        out[last].shows = Shows::NONE;
    } else if place.level == Level::Function {
        out[last].shows = Shows::FOUND;
    }
    if let Some(body) = node.child_by_field_name("body") {
        let inside = Place {
            depth: place.depth + 1,
            container: Some(label),
            level: if class { Level::Class } else { Level::Function },
        };
        statements(body, text, inside, &mut Vec::new(), out, limit - 1);
    }
}

/// The names an assignment at a module's or a class's level gives: each
/// name of its left side (`a, b = …`), of a chained one's too (`a = b =
/// …`), once a level.
fn assigned<'t>(
    assignment: Node<'_>,
    text: &'t str,
    place: Place<'t>,
    names: &mut Vec<&'t str>,
    out: &mut Vec<Symbol>,
) {
    let mut at = Some(assignment);
    while let Some(node) = at.filter(|n| n.kind() == "assignment") {
        let annotation = node
            .child_by_field_name("type")
            .and_then(|t| text.get(t.byte_range()))
            .map(squeeze);
        let mut targets = Vec::new();
        if let Some(left) = node.child_by_field_name("left") {
            targets_of(left, &mut targets);
        }
        for target in targets {
            let Some(name) = text.get(target.byte_range()) else {
                continue;
            };
            if names.contains(&name) || (place.level == Level::Module && name == "__all__") {
                continue;
            }
            names.push(name);
            let kind = match (constant_name(name), place.level) {
                (true, _) => SymbolKind::Constant,
                (false, Level::Class) => SymbolKind::Field,
                (false, _) => SymbolKind::Variable,
            };
            let typed = annotation.as_deref().map(|t| format!(": {t}"));
            push(
                out,
                text,
                target.byte_range(),
                typed.as_deref(),
                kind,
                assignment,
                place,
            );
        }
        at = node.child_by_field_name("right");
    }
}

/// The names an assignment's left side binds: a name, or the names of a
/// tuple or list of them (a starred one's too). An attribute or a
/// subscript binds none.
fn targets_of<'n>(node: Node<'n>, out: &mut Vec<Node<'n>>) {
    match node.kind() {
        "identifier" => out.push(node),
        "pattern_list" | "tuple_pattern" | "list_pattern" | "list_splat_pattern" => {
            let mut cursor = node.walk();
            for child in node.named_children(&mut cursor) {
                targets_of(child, out);
            }
        }
        _ => {}
    }
}

/// Whether a name is written as PEP 8 writes a constant: upper case, with
/// digits and underscores, a leading underscore or two allowed.
fn constant_name(name: &str) -> bool {
    let core = name.trim_start_matches('_');
    core.starts_with(|c: char| c.is_ascii_uppercase())
        && core
            .chars()
            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_')
}

/// One row: `name`'s bytes, `after` written after it (parameters, an
/// annotation), `item` the lines it holds.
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
        shows: Shows::ALL,
        crumb: Crumb::Name,
    });
}

fn squeeze(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The decorators of a decorated definition as written, without their `@`
/// and their arguments (`pytest.mark.skip` of `@pytest.mark.skip(…)`).
fn decorator_names<'t>(item: Node<'_>, text: &'t str) -> Vec<&'t str> {
    if item.kind() != "decorated_definition" {
        return Vec::new();
    }
    let mut cursor = item.walk();
    let found = item
        .named_children(&mut cursor)
        .filter(|c| c.kind() == "decorator")
        .filter_map(|d| {
            let mut expression = d.named_child(0)?;
            if expression.kind() == "call" {
                expression = expression.child_by_field_name("function")?;
            }
            text.get(expression.byte_range())
        })
        .collect();
    found
}

/// The last part of a dotted name.
fn last_part(name: &str) -> &str {
    name.rsplit('.').next().unwrap_or(name).trim()
}

// ---- Inheritance -----------------------------------------------------------------------

/// The classes of a file (every class may be subclassed), their methods
/// and class attributes as members, and those again as inheriting where
/// the class names a base. A name-mangled member (`__secret`) is the
/// class's own, which no subclass overrides.
pub(crate) fn declarations(node: Node<'_>, text: &str, out: &mut Vec<Declaration>) {
    if node.kind() == "class_definition" {
        class_declarations(node, text, out);
    }
    let mut cursor = node.walk();
    for child in node.named_children(&mut cursor) {
        declarations(child, text, out);
    }
}

fn class_declarations(class: Node<'_>, text: &str, out: &mut Vec<Declaration>) {
    let Some(name) = class.child_by_field_name("name") else {
        return;
    };
    let range = class
        .parent()
        .filter(|p| p.kind() == "decorated_definition")
        .unwrap_or(class)
        .byte_range();
    let container = Some(name.byte_range());
    out.push(Declaration {
        role: Role::Type,
        name: text[name.byte_range()].to_string(),
        name_range: name.byte_range(),
        range,
        container: None,
        concrete: true,
        reach: Default::default(),
        parts: false,
    });
    let inherits = class
        .child_by_field_name("superclasses")
        .is_some_and(|bases| {
            let mut cursor = bases.walk();
            let positional = bases
                .named_children(&mut cursor)
                .any(|b| !matches!(b.kind(), "keyword_argument" | "comment"));
            positional
        });
    let Some(body) = class.child_by_field_name("body") else {
        return;
    };
    let mut cursor = body.walk();
    for item in body.named_children(&mut cursor) {
        let mut members: Vec<Node<'_>> = Vec::new();
        match item.kind() {
            "function_definition" => members.extend(item.child_by_field_name("name")),
            "decorated_definition" => members.extend(
                item.child_by_field_name("definition")
                    .filter(|d| d.kind() == "function_definition")
                    .and_then(|d| d.child_by_field_name("name")),
            ),
            "expression_statement" => {
                let mut cursor = item.walk();
                for assignment in item.named_children(&mut cursor) {
                    if assignment.kind() == "assignment" {
                        if let Some(left) = assignment.child_by_field_name("left") {
                            targets_of(left, &mut members);
                        }
                    }
                }
            }
            _ => continue,
        }
        for member in members {
            let name = &text[member.byte_range()];
            if name.starts_with("__") && !name.ends_with("__") {
                continue;
            }
            let roles = [Some(Role::Member), inherits.then_some(Role::Inheriting)];
            for role in roles.into_iter().flatten() {
                // A property's setter shares its getter's name: one
                // declaration of each role.
                if out
                    .iter()
                    .any(|d| d.role == role && d.name == name && d.container == container)
                {
                    continue;
                }
                out.push(Declaration {
                    role,
                    name: name.to_string(),
                    name_range: member.byte_range(),
                    range: item.byte_range(),
                    container: container.clone(),
                    concrete: true,
                    reach: Default::default(),
                    parts: false,
                });
            }
        }
    }
}

// ---- Tests -----------------------------------------------------------------------------

/// pytest's and unittest's tests as the tree shows them, by their own
/// rules for what they collect: a function of the file whose name starts
/// with `test` (`async def` too), a class whose name starts with `Test` or
/// that derives from a `TestCase` (`unittest.TestCase`,
/// `IsolatedAsyncioTestCase`, Django's) as a group with its `test…`
/// methods in it and its nested test classes under it. A test under
/// `@pytest.mark.skip` or `@unittest.skip` (any decorator whose last part
/// is `skip`) is skipped; `skipIf`, `skipif` and `xfail` decide when the
/// test runs, so they are not. The title is the name as written, which is
/// how both runners name it (pytest's parametrised cases add their ids in
/// brackets, which the runner matches).
///
/// The file's main guard, `if __name__ == "__main__":` (either quote,
/// either side), is one call too, titled `__main__`, not a group, its
/// name the `if`'s condition: the run icon on that line runs the file as
/// a program, the test runner's `python` configuration for that title.
pub(crate) fn test_calls(root: Node<'_>, text: &str, out: &mut Vec<TestCall>) {
    let mut cursor = root.walk();
    for child in root.named_children(&mut cursor) {
        if child.kind() == "if_statement" {
            if let Some(condition) = main_guard(child, text) {
                out.push(TestCall {
                    group: false,
                    title: "__main__".to_string(),
                    pattern: None,
                    name_range: condition,
                    range: child.byte_range(),
                    parent: None,
                    skipped: false,
                    only: false,
                });
            }
            continue;
        }
        test_definition(child, text, None, out);
    }
}

/// The test a statement of a module or of a test class's body defines, and
/// what it holds. `parent`: the test class it stands in.
fn test_definition(item: Node<'_>, text: &str, parent: Option<usize>, out: &mut Vec<TestCall>) {
    let node = match item.kind() {
        "decorated_definition" => match item.child_by_field_name("definition") {
            Some(node) => node,
            None => return,
        },
        "function_definition" | "class_definition" => item,
        _ => return,
    };
    let Some(name) = node.child_by_field_name("name") else {
        return;
    };
    let title = &text[name.byte_range()];
    let group = node.kind() == "class_definition";
    let test = if group {
        title.starts_with("Test") || derives_test_case(node, text)
    } else {
        title.starts_with("test")
    };
    if !test {
        return;
    }
    let skipped = decorator_names(item, text)
        .iter()
        .any(|d| last_part(d) == "skip");
    out.push(TestCall {
        group,
        title: title.to_string(),
        pattern: None,
        name_range: name.byte_range(),
        range: item.byte_range(),
        parent,
        skipped,
        only: false,
    });
    if !group {
        return;
    }
    let inside = Some(out.len() - 1);
    if let Some(body) = node.child_by_field_name("body") {
        let mut cursor = body.walk();
        for child in body.named_children(&mut cursor) {
            test_definition(child, text, inside, out);
        }
    }
}

/// Whether a class names a base that is a `TestCase` (the last part of
/// its dotted name ends so: `TestCase`, `unittest.TestCase`,
/// `IsolatedAsyncioTestCase`, `django.test.SimpleTestCase`).
fn derives_test_case(class: Node<'_>, text: &str) -> bool {
    let Some(bases) = class.child_by_field_name("superclasses") else {
        return false;
    };
    let mut cursor = bases.walk();
    let found = bases.named_children(&mut cursor).any(|base| {
        matches!(base.kind(), "identifier" | "attribute")
            && last_part(&text[base.byte_range()]).ends_with("TestCase")
    });
    found
}

/// The condition of a main guard, `__name__ == "__main__"` or the other
/// way round, with no prefix on the string and nothing else in it.
fn main_guard(statement: Node<'_>, text: &str) -> Option<Range<usize>> {
    let condition = statement.child_by_field_name("condition")?;
    if condition.kind() != "comparison_operator" || condition.named_child_count() != 2 {
        return None;
    }
    let operator = condition.child_by_field_name("operators")?;
    if operator.kind() != "==" {
        return None;
    }
    let (a, b) = (condition.named_child(0)?, condition.named_child(1)?);
    let name = |n: Node<'_>| n.kind() == "identifier" && &text[n.byte_range()] == "__name__";
    let main = |n: Node<'_>| {
        n.kind() == "string" && matches!(&text[n.byte_range()], "\"__main__\"" | "'__main__'")
    };
    ((name(a) && main(b)) || (main(a) && name(b))).then(|| condition.byte_range())
}

/// The modules a file imports, in source order and as written: `import
/// a.b` and `import a.b as c` give `a.b`, `from a.b import c` gives `a.b`,
/// `from . import x` gives `.`, `from ..pkg import y` gives `..pkg`, and
/// `from __future__ import …` gives `__future__`. Imports inside a
/// function or a `try` count too.
pub(crate) fn imports(node: Node<'_>, text: &str, out: &mut Vec<String>) {
    match node.kind() {
        "import_statement" => {
            let mut cursor = node.walk();
            for name in node.children_by_field_name("name", &mut cursor) {
                let module = match name.kind() {
                    "aliased_import" => name.child_by_field_name("name"),
                    _ => Some(name),
                };
                out.extend(module.and_then(|m| text.get(m.byte_range())).map(squeeze));
            }
            return;
        }
        "import_from_statement" => {
            let module = node.child_by_field_name("module_name");
            out.extend(module.and_then(|m| text.get(m.byte_range())).map(squeeze));
            return;
        }
        "future_import_statement" => {
            out.push("__future__".to_string());
            return;
        }
        // A string holds no import.
        "string" | "comment" => return,
        _ => {}
    }
    let mut cursor = node.walk();
    for child in node.named_children(&mut cursor) {
        imports(child, text, out);
    }
}

// ---- Lines -----------------------------------------------------------------------------

/// A Python text's code as `complete-statement` and the indenter read it:
/// strings and comments skipped, brackets counted.
#[derive(Default)]
struct Code {
    /// Where the code ends: before a comment, white space trimmed.
    end: usize,
    /// Brackets still open at the end.
    open: usize,
    /// A string left open at the end.
    in_string: bool,
    /// The first `:` outside brackets and strings that ends a head (not a
    /// lambda's, not `:=`).
    colon: Option<usize>,
}

fn read(code: &str) -> Code {
    let bytes = code.as_bytes();
    let mut out = Code::default();
    let mut end = 0;
    let mut lambdas = 0usize;
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        let rest = &code[i..];
        match b {
            b'#' => {
                // To the line's end.
                i += rest.find('\n').unwrap_or(rest.len());
                continue;
            }
            b'"' | b'\'' => {
                let quote = if rest.starts_with("\"\"\"") || rest.starts_with("'''") {
                    &rest[..3]
                } else {
                    &rest[..1]
                };
                let body = &rest[quote.len()..];
                let mut j = 0;
                let close = loop {
                    if j >= body.len() {
                        break None;
                    }
                    let c = body.as_bytes()[j];
                    if c == b'\\' {
                        j += 2;
                        continue;
                    }
                    if body[j..].starts_with(quote) {
                        break Some(j);
                    }
                    // A short string ends with its line.
                    if c == b'\n' && quote.len() == 1 {
                        break None;
                    }
                    j += body[j..].chars().next().map_or(1, char::len_utf8);
                };
                match close {
                    Some(j) => {
                        i += quote.len() + j + quote.len();
                        end = i;
                        continue;
                    }
                    None => {
                        out.in_string = true;
                        out.end = code.len();
                        return out;
                    }
                }
            }
            b'(' | b'[' | b'{' => out.open += 1,
            b')' | b']' | b'}' => out.open = out.open.saturating_sub(1),
            b':' if out.open == 0 && !rest.starts_with(":=") => {
                if lambdas > 0 {
                    lambdas -= 1;
                } else if out.colon.is_none() {
                    out.colon = Some(i);
                }
            }
            _ if out.open == 0
                && rest.starts_with("lambda")
                && !word_byte(bytes.get(i + 6).copied())
                && !(i > 0 && word_byte(Some(bytes[i - 1]))) =>
            {
                lambdas += 1;
            }
            _ => {}
        }
        let len = rest.chars().next().map_or(1, char::len_utf8);
        if !b.is_ascii_whitespace() {
            end = i + len;
        }
        i += len;
    }
    out.end = end;
    out
}

fn word_byte(b: Option<u8>) -> bool {
    b.is_some_and(|b| b.is_ascii_alphanumeric() || b == b'_')
}

/// The leading word of `code` and what follows it.
fn first_word(code: &str) -> (&str, &str) {
    let end = code
        .find(|c: char| !(c.is_alphanumeric() || c == '_'))
        .unwrap_or(code.len());
    (&code[..end], &code[end..])
}

/// Whether `code` (a statement from its start, over several lines if it
/// runs so, its brackets closed) is a block head still without its `:`.
pub(crate) fn takes_body(code: &str) -> bool {
    let code = code.trim_start();
    let (mut word, mut rest) = first_word(code);
    if word == "async" {
        (word, rest) = first_word(rest.trim_start());
    }
    let head = match word {
        "if" | "elif" | "while" | "for" | "with" | "def" | "class" | "except" => true,
        "else" | "try" | "finally" => rest.trim().is_empty(),
        // Soft keywords: a statement when a space parts the word from a
        // subject (`match (a, b)`), a name when it is assigned, called
        // or read (`match = 1`, `match(x)`, `match.group()`).
        "match" | "case" => {
            let after = rest.trim_start();
            rest.starts_with([' ', '\t'])
                && !after.is_empty()
                && !after.starts_with(['=', '.', ',', ')', ']', '}', ':', ';'])
                && !matches!(
                    after.get(..2),
                    Some("+=" | "-=" | "*=" | "/=" | "%=" | "&=" | "|=" | "^=" | "@=")
                )
        }
        _ => false,
    };
    head && read(code).colon.is_none()
}

/// The indenter's step after `line` ([`crate::indent::after_line`]).
pub(crate) fn step_after(line: &str) -> Step {
    let code = read(line);
    if code.in_string || code.open > 0 {
        return Step::Same;
    }
    let text = line[..code.end].trim();
    if text.ends_with(':') {
        return Step::Deeper;
    }
    let (word, rest) = first_word(text);
    let ends = matches!(word, "return" | "pass" | "raise" | "break" | "continue")
        && (rest.is_empty() || rest.starts_with([' ', '\t', '(', '[', '{', '"', '\'']))
        && !text.ends_with('\\');
    if ends {
        Step::Shallower
    } else {
        Step::Same
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn heads_without_their_colon_take_a_body() {
        for (code, head) in [
            ("if x > 1", true),
            ("elif x", true),
            ("else", true),
            ("try", true),
            ("finally", true),
            ("except ValueError as e", true),
            ("except", true),
            ("for i in range(3)", true),
            ("async for i in it", true),
            ("while True", true),
            ("with open(p) as f", true),
            ("async with lock", true),
            ("def f(a, b=1) -> int", true),
            ("async def f()", true),
            ("class A(B)", true),
            ("match command", true),
            ("match (a, b)", true),
            ("case [x, *rest] if x > 0", true),
            ("case _", true),
            // Already with its colon, or a one-line body after it.
            ("if x:", false),
            ("if x: return y", false),
            ("def f(x: int) -> dict[str, int]:", false),
            ("else:", false),
            // A lambda's or a walrus's colon is no head's.
            ("if (n := len(a)) > 1", true),
            ("if f(lambda x: x)", true),
            ("if key := lambda y: y", true),
            ("if key := lambda y: y:", false),
            // A `:` in a string or a comment is none.
            ("if s == ':'", true),
            ("if s  # see:", true),
            // Over several lines.
            ("if (a and\n        b)", true),
            ("def f(\n    a: int,\n    b,\n)", true),
            // Not heads.
            ("x = 1", false),
            ("lambda x: x", false),
            ("return x", false),
            ("match = 1", false),
            ("match(x)", false),
            ("match.group(1)", false),
            ("case += 1", false),
            ("else_branch()", false),
            ("iffy = 2", false),
            ("print(x)", false),
        ] {
            assert_eq!(takes_body(code), head, "{code:?}");
        }
    }

    #[test]
    fn constants_are_the_names_written_in_upper_case() {
        for (name, constant) in [
            ("LIMIT", true),
            ("MAX_SIZE_2", true),
            ("_PRIVATE", true),
            ("__ALL_CAPS", true),
            ("A", true),
            ("count", false),
            ("Shape", false),
            ("_", false),
            ("__version__", false),
            ("HTTPError", false),
            ("x1", false),
        ] {
            assert_eq!(constant_name(name), constant, "{name}");
        }
    }
}
