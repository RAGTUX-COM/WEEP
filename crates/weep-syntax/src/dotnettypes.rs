//! The types a C# or F# file declares, each with the name its compiled
//! assembly gives it (the C# and F# pack's rung 6, `docs/csharp.md`):
//! what `ilspycmd -t` takes for the decompiled view of the type under the
//! caret, and the name the test-to-tested jump starts from.
//!
//! - C#: classes, structs, interfaces, enums, records (both kinds) and
//!   delegates, in namespaces of both forms, nested at any depth.
//! - F#: a top-level module (a static class named by its whole dotted
//!   name), modules inside namespaces or modules, and the types of a
//!   `type ... and ...` group (unions, records, classes, interfaces,
//!   structs); an abbreviation (`type L = list<int>`) is no type of its
//!   own, though one to a bare name (`type Id = int`) reads as a union of
//!   one case in the grammar and is listed.
//!
//! The name is the metadata's: the namespace's dots, `+` before a nested
//! type's own name, a generic type's parameter count after a backtick
//! (`Demo.Box`1+Item`). What the compiler renames is not followed: an F#
//! module that shares a type's name gets `Module` after its own in the
//! assembly (`[<CompilationRepresentation>]`), which this reads as written.

use crate::structure::SyntaxTree;
use crate::Language;
use std::ops::Range;
use tree_sitter::Node;

/// A type declared in the text. Ranges are bytes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeclaredType {
    /// Its own name as written (`Box`, F# backticks taken off).
    pub name: String,
    /// The name its assembly gives it (`Demo.Box`1+Item`).
    pub full_name: String,
    /// The whole declaration.
    pub range: Range<usize>,
    /// Its name.
    pub name_range: Range<usize>,
}

impl SyntaxTree {
    /// The types `text` declares, an outer type before what is inside it.
    /// Another grammar than C#'s and F#'s has none here.
    pub fn declared_types(&self, text: &str) -> Vec<DeclaredType> {
        let root = self.tree().root_node();
        let mut out = Vec::new();
        match self.language() {
            Language::CSharp => cs_in(root, text, "", None, &mut out),
            Language::FSharp => fs_in(root, text, "", None, &mut out),
            _ => {}
        }
        out
    }
}

/// The innermost of `types` whose declaration holds the byte `at`.
pub fn type_at(types: &[DeclaredType], at: usize) -> Option<&DeclaredType> {
    types
        .iter()
        .filter(|t| t.range.start <= at && at <= t.range.end)
        .min_by_key(|t| t.range.end - t.range.start)
}

fn named(node: Node<'_>) -> Vec<Node<'_>> {
    let mut cursor = node.walk();
    node.named_children(&mut cursor).collect()
}

fn joined(prefix: &str, name: &str) -> String {
    if prefix.is_empty() {
        name.to_string()
    } else {
        format!("{prefix}.{name}")
    }
}

/// The metadata name of a type called `own` with `arity` generic
/// parameters, in the namespace `prefix` or inside the type `outer`.
fn metadata_name(prefix: &str, outer: Option<&str>, own: &str, arity: usize) -> String {
    let own = if arity > 0 {
        format!("{own}`{arity}")
    } else {
        own.to_string()
    };
    match outer {
        Some(outer) => format!("{outer}+{own}"),
        None => joined(prefix, &own),
    }
}

// ---- C# ------------------------------------------------------------------------------

const CS_TYPES: [&str; 6] = [
    "class_declaration",
    "struct_declaration",
    "interface_declaration",
    "enum_declaration",
    "record_declaration",
    "delegate_declaration",
];

fn cs_in(
    node: Node<'_>,
    text: &str,
    prefix: &str,
    outer: Option<&str>,
    out: &mut Vec<DeclaredType>,
) {
    // A file-scoped namespace names what follows it in the same list.
    let mut prefix = prefix.to_string();
    for child in named(node) {
        match child.kind() {
            "file_scoped_namespace_declaration" => {
                if let Some(name) = child.child_by_field_name("name") {
                    prefix = joined(&prefix, &text[name.byte_range()]);
                }
                cs_in(child, text, &prefix, outer, out);
            }
            "namespace_declaration" => {
                let inner = child
                    .child_by_field_name("name")
                    .map(|n| joined(&prefix, &text[n.byte_range()]))
                    .unwrap_or_else(|| prefix.clone());
                if let Some(body) = child.child_by_field_name("body") {
                    cs_in(body, text, &inner, outer, out);
                }
            }
            kind if CS_TYPES.contains(&kind) => {
                let Some(name) = child.child_by_field_name("name") else {
                    continue;
                };
                let own = text[name.byte_range()].trim_start_matches('@').to_string();
                let arity = named(child)
                    .into_iter()
                    .find(|n| n.kind() == "type_parameter_list")
                    .map_or(0, |list| {
                        named(list)
                            .into_iter()
                            .filter(|p| p.kind() == "type_parameter")
                            .count()
                    });
                let full_name = metadata_name(&prefix, outer, &own, arity);
                out.push(DeclaredType {
                    name: own,
                    full_name: full_name.clone(),
                    range: child.byte_range(),
                    name_range: name.byte_range(),
                });
                if let Some(body) = child.child_by_field_name("body") {
                    cs_in(body, text, &prefix, Some(&full_name), out);
                }
            }
            "declaration_list" => cs_in(child, text, &prefix, outer, out),
            _ => {}
        }
    }
}

// ---- F# ------------------------------------------------------------------------------

/// An F# name without its double backticks.
fn unticked(name: &str) -> &str {
    name.strip_prefix("``")
        .and_then(|n| n.strip_suffix("``"))
        .unwrap_or(name)
}

/// The definitions of a `type` group that are types of their own.
const FS_TYPES: [&str; 5] = [
    "union_type_defn",
    "record_type_defn",
    "anon_type_defn",
    "class_type_defn",
    "interface_type_defn",
];

fn fs_in(
    node: Node<'_>,
    text: &str,
    prefix: &str,
    outer: Option<&str>,
    out: &mut Vec<DeclaredType>,
) {
    for child in named(node) {
        match child.kind() {
            "namespace" => {
                let inner = named(child)
                    .into_iter()
                    .find(|n| n.kind() == "long_identifier")
                    .map(|n| joined(prefix, &text[n.byte_range()]))
                    .unwrap_or_else(|| prefix.to_string());
                fs_in(child, text, &inner, outer, out);
            }
            "named_module" => {
                let Some(name) = child.child_by_field_name("name") else {
                    continue;
                };
                let written = &text[name.byte_range()];
                let full_name = joined(prefix, written);
                let own = written.rsplit('.').next().unwrap_or(written).to_string();
                out.push(DeclaredType {
                    name: own,
                    full_name: full_name.clone(),
                    range: child.byte_range(),
                    name_range: name.byte_range(),
                });
                fs_in(child, text, prefix, Some(&full_name), out);
            }
            "module_defn" => {
                let Some(name) = named(child).into_iter().find(|n| n.kind() == "identifier") else {
                    continue;
                };
                let own = unticked(&text[name.byte_range()]).to_string();
                let full_name = metadata_name(prefix, outer, &own, 0);
                out.push(DeclaredType {
                    name: own,
                    full_name: full_name.clone(),
                    range: child.byte_range(),
                    name_range: name.byte_range(),
                });
                fs_in(child, text, prefix, Some(&full_name), out);
            }
            "type_definition" => {
                for defn in named(child)
                    .into_iter()
                    .filter(|d| FS_TYPES.contains(&d.kind()))
                {
                    let Some(type_name) = named(defn).into_iter().find(|n| n.kind() == "type_name")
                    else {
                        continue;
                    };
                    let Some(name) = type_name.child_by_field_name("type_name") else {
                        continue;
                    };
                    let own = unticked(&text[name.byte_range()]).to_string();
                    let arity = named(type_name)
                        .into_iter()
                        .find(|n| n.kind() == "type_arguments")
                        .map_or(0, |args| {
                            named(args)
                                .into_iter()
                                .filter(|a| a.kind() == "type_argument_defn")
                                .count()
                        });
                    // A lone type's declaration holds its `type` keyword
                    // and attributes; a group's each its own definition.
                    let range = if named(child).len() == 1 {
                        child.byte_range()
                    } else {
                        defn.byte_range()
                    };
                    out.push(DeclaredType {
                        name: own.clone(),
                        full_name: metadata_name(prefix, outer, &own, arity),
                        range,
                        name_range: name.byte_range(),
                    });
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(language: Language, text: &str) -> Vec<String> {
        let tree = SyntaxTree::parse(language, text).unwrap();
        tree.declared_types(text)
            .into_iter()
            .map(|t| format!("{} {}", t.name, t.full_name))
            .collect()
    }

    #[test]
    fn csharps_types_in_both_namespace_forms_nested_and_generic() {
        let text = "namespace A.B { public interface I<T> {} public enum E { X } \
                    public delegate void D(); public record struct R(int X); \
                    public record P(int Y); struct S {} \
                    class C<T, U> { class N { class M {} } } }";
        assert_eq!(
            names(Language::CSharp, text),
            [
                "I A.B.I`1",
                "E A.B.E",
                "D A.B.D",
                "R A.B.R",
                "P A.B.P",
                "S A.B.S",
                "C A.B.C`2",
                "N A.B.C`2+N",
                "M A.B.C`2+N+M",
            ]
        );
        let scoped =
            "namespace Demo.Shapes;\n\npublic class Circle\n{\n    public class Inner {}\n}\n\
                      public static class Program { static void Main() {} }\n";
        assert_eq!(
            names(Language::CSharp, scoped),
            [
                "Circle Demo.Shapes.Circle",
                "Inner Demo.Shapes.Circle+Inner",
                "Program Demo.Shapes.Program",
            ]
        );
        // No namespace; a namespace inside a namespace; `@` names.
        let bare = "class @class {} namespace O { namespace I { class K {} } }";
        assert_eq!(names(Language::CSharp, bare), ["class class", "K O.I.K"]);
    }

    #[test]
    fn the_innermost_type_holds_the_caret() {
        let text = "namespace Demo;\nclass Outer\n{\n    class Inner\n    {\n        int x;\n    }\n    int y;\n}\n";
        let tree = SyntaxTree::parse(Language::CSharp, text).unwrap();
        let types = tree.declared_types(text);
        let at = |needle: &str| {
            type_at(&types, text.find(needle).unwrap()).map(|t| t.full_name.as_str())
        };
        assert_eq!(at("int x"), Some("Demo.Outer+Inner"));
        assert_eq!(at("int y"), Some("Demo.Outer"));
        assert_eq!(at("namespace"), None);
    }

    #[test]
    fn fsharps_modules_and_types() {
        let text = "namespace Demo.Ns\n\ntype Shape<'T> =\n    | Circle of float\n\n\
                    module Inner =\n    type R = { X: int }\n    let f x = x\n\n\
                    type C() =\n    member _.M() = 1\nand ``Odd Name`` = { Y: int }\n\n\
                    type L = list<int>\n";
        assert_eq!(
            names(Language::FSharp, text),
            [
                "Shape Demo.Ns.Shape`1",
                "Inner Demo.Ns.Inner",
                "R Demo.Ns.Inner+R",
                "C Demo.Ns.C",
                "Odd Name Demo.Ns.Odd Name",
            ]
        );
        let top = "module Demo.Main\n\ntype T = A | B\nmodule M =\n    let x = 1\n";
        assert_eq!(
            names(Language::FSharp, top),
            ["Main Demo.Main", "T Demo.Main+T", "M Demo.Main+M"]
        );
    }

    #[test]
    fn other_grammars_declare_none_here() {
        let tree = SyntaxTree::parse(Language::Rust, "struct S;").unwrap();
        assert!(tree.declared_types("struct S;").is_empty());
    }
}
