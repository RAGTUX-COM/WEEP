//! C#'s declarations that take part in inheritance, for the gutter's marks
//! (`crate::relations`; `docs/csharp.md`, "The inheritance marks").
//!
//! C# says more than a name where a member stands for another's, and this
//! keeps it ([`Reach`]): a member written `override` replaces one of a base
//! class, never an interface's; one written `IShape.Area` implements that
//! interface's alone; any other implements an interface's only when it is
//! public. A method's parameters are counted, so an overload is told from
//! its neighbour (two of one count are not: the first is taken).
//!
//! - **Types**: classes, structs, interfaces and both kinds of record.
//!   A `sealed` class and a struct have no subtype, and are here all the
//!   same: the go-to-super action starts from the type around the caret. A
//!   `static` class, an enum and a delegate inherit nothing and are not.
//! - **Members others supply or replace**: an interface's methods,
//!   properties, indexers and events (a `static` one only when it is
//!   `abstract` or `virtual`), and a class's that are `abstract`, `virtual`
//!   or `override` and not `sealed`, in a class that is not `sealed`.
//! - **Members that may stand for another's**: those above of a type with a
//!   base list, or of a `partial` one, whose base list may be in another
//!   file; a positional record's parameters are its properties. A `new`
//!   member hides and is none.

use crate::relations::{Above, Declaration, Holder, Reach, Role};
use std::ops::Range;
use tree_sitter::Node;

/// How deep the walk goes (a parser's tree of broken code can be deep).
const DEEPEST: usize = 200;

pub(crate) fn is_type(kind: &str) -> bool {
    matches!(
        kind,
        "class_declaration" | "struct_declaration" | "interface_declaration" | "record_declaration"
    )
}

pub(crate) fn declarations(root: Node<'_>, text: &str, out: &mut Vec<Declaration>) {
    declared(root, text, out, DEEPEST);
}

/// The types among `node`'s children and in the namespaces, bodies and
/// `#if` blocks there.
fn declared(node: Node<'_>, text: &str, out: &mut Vec<Declaration>, limit: usize) {
    if limit == 0 {
        return;
    }
    let mut cursor = node.walk();
    for child in node.named_children(&mut cursor) {
        let kind = child.kind();
        if is_type(kind) {
            type_declared(child, text, out);
        }
        if is_type(kind)
            || kind.starts_with("preproc_")
            || matches!(
                kind,
                "namespace_declaration" | "file_scoped_namespace_declaration" | "declaration_list"
            )
        {
            declared(child, text, out, limit - 1);
        }
    }
}

/// A member of a type as written.
struct Member<'t> {
    name: &'t str,
    name_range: Range<usize>,
    range: Range<usize>,
    modifiers: Vec<&'t str>,
    /// The simple name of the interface an explicit implementation names.
    explicit: Option<&'t str>,
    /// How many parameters a method or an indexer has.
    parameters: Option<usize>,
    /// Whether it has a body.
    body: bool,
}

impl Member<'_> {
    fn is(&self, modifier: &str) -> bool {
        self.modifiers.contains(&modifier)
    }
}

fn modifiers<'t>(node: Node<'_>, text: &'t str) -> Vec<&'t str> {
    let mut cursor = node.walk();
    node.named_children(&mut cursor)
        .filter(|c| c.kind() == "modifier")
        .filter_map(|c| text.get(c.byte_range()))
        .collect()
}

fn child_of_kind<'n>(node: Node<'n>, kind: &str) -> Option<Node<'n>> {
    let mut cursor = node.walk();
    let found = node.children(&mut cursor).find(|c| c.kind() == kind);
    found
}

/// How many parameters a list holds: by its commas, as the grammar gives a
/// `params` one no node of its own.
fn parameters_in(list: Node<'_>) -> usize {
    let mut cursor = list.walk();
    let mut commas = 0;
    let mut any = false;
    for child in list.children(&mut cursor) {
        match child.kind() {
            "," => commas += 1,
            "comment" => {}
            _ => any |= child.is_named(),
        }
    }
    commas + usize::from(any)
}

/// The last name of `Probe.IShape<T>`: `IShape`.
fn simple_name<'t>(node: Node<'_>, text: &'t str) -> Option<&'t str> {
    let mut node = node;
    for _ in 0..DEEPEST {
        node = match node.kind() {
            "identifier" => return text.get(node.byte_range()),
            "qualified_name" => node.child_by_field_name("name")?,
            _ => node.named_child(0)?,
        };
    }
    None
}

fn has_body(member: Node<'_>) -> bool {
    if member.child_by_field_name("body").is_some()
        || member.child_by_field_name("value").is_some()
        || child_of_kind(member, "arrow_expression_clause").is_some()
    {
        return true;
    }
    let Some(accessors) = member.child_by_field_name("accessors") else {
        return false;
    };
    let mut cursor = accessors.walk();
    let any = accessors
        .named_children(&mut cursor)
        .any(|a| a.child_by_field_name("body").is_some());
    any
}

/// The members written in a type's body, in its `#if` blocks too, and a
/// positional record's parameters.
fn members_of<'t>(ty: Node<'_>, text: &'t str) -> Vec<Member<'t>> {
    let mut out = Vec::new();
    if ty.kind() == "record_declaration" {
        if let Some(list) = child_of_kind(ty, "parameter_list") {
            let mut cursor = list.walk();
            for parameter in list.named_children(&mut cursor) {
                let Some(name) = parameter.child_by_field_name("name") else {
                    continue;
                };
                out.push(Member {
                    name: text.get(name.byte_range()).unwrap_or_default(),
                    name_range: name.byte_range(),
                    range: parameter.byte_range(),
                    modifiers: vec!["public"],
                    explicit: None,
                    parameters: None,
                    body: true,
                });
            }
        }
    }
    if let Some(body) = ty.child_by_field_name("body") {
        members_in(body, text, &mut out, DEEPEST);
    }
    out
}

fn members_in<'t>(body: Node<'_>, text: &'t str, out: &mut Vec<Member<'t>>, limit: usize) {
    if limit == 0 {
        return;
    }
    let mut cursor = body.walk();
    for node in body.named_children(&mut cursor) {
        let mut names = Vec::new();
        match node.kind() {
            kind if kind.starts_with("preproc_") => members_in(node, text, out, limit - 1),
            "method_declaration" | "property_declaration" | "event_declaration" => {
                names.extend(node.child_by_field_name("name"))
            }
            "indexer_declaration" => names.extend(child_of_kind(node, "this")),
            // `event Action? Opened, Closed;`
            "event_field_declaration" => {
                if let Some(variables) = child_of_kind(node, "variable_declaration") {
                    let mut cursor = variables.walk();
                    names.extend(
                        variables
                            .named_children(&mut cursor)
                            .filter(|v| v.kind() == "variable_declarator")
                            .filter_map(|v| v.child_by_field_name("name")),
                    );
                }
            }
            _ => {}
        }
        for name in names {
            out.push(Member {
                name: text.get(name.byte_range()).unwrap_or_default(),
                name_range: name.byte_range(),
                range: node.byte_range(),
                modifiers: modifiers(node, text),
                explicit: child_of_kind(node, "explicit_interface_specifier")
                    .and_then(|e| simple_name(e.named_child(0)?, text)),
                parameters: node.child_by_field_name("parameters").map(parameters_in),
                body: has_body(node),
            });
        }
    }
}

/// Whether a type of another place supplies or replaces `member`.
fn is_open(member: &Member<'_>, interface: bool, sealed: bool) -> bool {
    if member.explicit.is_some() || member.is("sealed") || member.is("private") {
        return false;
    }
    if interface {
        return !member.is("static") || member.is("abstract") || member.is("virtual");
    }
    !sealed && (member.is("abstract") || member.is("virtual") || member.is("override"))
}

/// The members of a type `member` may stand for, `None` where it cannot.
fn holder(member: &Member<'_>, interface: bool) -> Option<Holder> {
    if let Some(named) = member.explicit {
        return Some(Holder::Named(named.to_string()));
    }
    // An interface's own member hides one of an interface above it.
    if interface || member.is("new") {
        return None;
    }
    if member.is("override") {
        return Some(Holder::Class);
    }
    member.is("public").then_some(Holder::Interface)
}

fn type_declared(ty: Node<'_>, text: &str, out: &mut Vec<Declaration>) {
    let Some(name) = ty.child_by_field_name("name").map(|n| n.byte_range()) else {
        return;
    };
    let written = modifiers(ty, text);
    if written.contains(&"static") {
        return;
    }
    let interface = ty.kind() == "interface_declaration";
    // A `record struct` is a `record_declaration` with the word in it.
    let sealed = written.contains(&"sealed")
        || ty.kind() == "struct_declaration"
        || child_of_kind(ty, "struct").is_some();
    let inherits = child_of_kind(ty, "base_list").is_some() || written.contains(&"partial");
    out.push(Declaration {
        role: Role::Type,
        name: text.get(name.clone()).unwrap_or_default().to_string(),
        name_range: name.clone(),
        range: ty.byte_range(),
        container: None,
        concrete: !interface && !written.contains(&"abstract"),
        reach: Reach::default(),
        parts: written.contains(&"partial"),
    });
    for member in members_of(ty, text) {
        let open = is_open(&member, interface, sealed).then_some((Role::Member, Holder::Any));
        let above = holder(&member, interface)
            .filter(|_| inherits)
            .map(|holder| (Role::Inheriting, holder));
        for (role, holder) in [open, above].into_iter().flatten() {
            out.push(declaration(&member, role, holder, &name, interface));
        }
    }
}

fn declaration(
    member: &Member<'_>,
    role: Role,
    holder: Holder,
    container: &Range<usize>,
    interface: bool,
) -> Declaration {
    Declaration {
        role,
        name: member.name.to_string(),
        name_range: member.name_range.clone(),
        range: member.range.clone(),
        container: Some(container.clone()),
        // `public string Name { get; set; }` and an event of a class have
        // no body written, and are whole all the same.
        concrete: member.body || !(interface || member.is("abstract")),
        reach: Reach {
            holder,
            parameters: member.parameters,
        },
        parts: member.is("partial"),
    }
}

/// What the type declared at byte `at` holds for a subtype's member `name`
/// that reaches for `reach`.
pub(crate) fn member_above(
    root: Node<'_>,
    text: &str,
    at: usize,
    name: &str,
    reach: &Reach,
) -> Above {
    let mut node = root.descendant_for_byte_range(at, at);
    while let Some(n) = node.filter(|n| !is_type(n.kind())) {
        node = n.parent();
    }
    let Some(ty) = node else {
        return Above::Nothing;
    };
    let interface = ty.kind() == "interface_declaration";
    let own_name = ty.child_by_field_name("name").map(|n| n.byte_range());
    let Some(own_name) = own_name else {
        return Above::Nothing;
    };
    let looks_here = match &reach.holder {
        Holder::Any | Holder::Interface => true,
        Holder::Class => !interface,
        Holder::Named(named) => interface && text.get(own_name.clone()) == Some(named),
    };
    if !looks_here {
        return Above::Nothing;
    }
    let members = members_of(ty, text);
    let found = members
        .iter()
        .find(|m| m.explicit.is_none() && m.name == name && m.parameters == reach.parameters);
    let Some(member) = found else {
        return Above::Nothing;
    };
    // The base class has such a member: what an interface above it asks for
    // is that one, not the subtype's, which hides it.
    if reach.holder == Holder::Interface && !interface {
        return Above::Hidden;
    }
    if !is_open(member, interface, false) {
        return Above::Nothing;
    }
    Above::Member(declaration(
        member,
        Role::Member,
        Holder::Any,
        &own_name,
        interface,
    ))
}
