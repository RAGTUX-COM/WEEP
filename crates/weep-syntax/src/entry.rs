//! A source file's entry points, read off the tree: where a program starts,
//! for the gutter's run icon (`workspace/main_icons.rs`), what it starts
//! being the build tool's or the language's to say.
//!
//! - C and C++: a `main` at the file's top level.
//! - C# (the C# and F# pack's rung 2): a `static` method named `Main` in a
//!   class, a struct or a record; else the file's first top-level
//!   statement, where a program of top-level statements starts.
//! - F#: the function a `[<EntryPoint>]` attribute marks.
//! - Go (the Go pack's rung 2, `docs/go.md`): a top-level `func main()`
//!   with no parameters and no results, in a file of `package main`.
//! - Java and Kotlin (the Java and Kotlin pack's rung 2): `jvm_entry.rs`.
//!
//! Another grammar has none.

use crate::structure::SyntaxTree;
use crate::Language;
use std::ops::Range;
use tree_sitter::Node;

// The Java and Kotlin pack's rung 2 (`docs/java.md`, "Rung 2: run").
#[path = "jvm_entry.rs"]
mod jvm_entry;

impl SyntaxTree {
    /// The entry points of `text`, each the bytes its icon stands on: a
    /// function's name, or an empty range at a statement's start (a
    /// top-level program has no name).
    pub fn entry_points(&self, text: &str) -> Vec<Range<usize>> {
        let root = self.tree().root_node();
        match self.language() {
            Language::C | Language::Cpp => self
                .symbols(text)
                .into_iter()
                .filter(|s| {
                    s.depth == 0
                        && s.name == "main"
                        && s.kind == crate::symbols::SymbolKind::Function
                })
                .map(|s| s.range)
                .collect(),
            Language::CSharp => csharp(root, text),
            Language::FSharp => fsharp(root, text),
            Language::Go => go(root, text),
            Language::Java => jvm_entry::java(root, text),
            Language::Kotlin => jvm_entry::kotlin(root, text),
            _ => Vec::new(),
        }
    }
}

fn named(node: Node<'_>) -> Vec<Node<'_>> {
    let mut cursor = node.walk();
    node.named_children(&mut cursor).collect()
}

/// C#'s `static ... Main(...)` in a type, else the first top-level
/// statement.
fn csharp(root: Node<'_>, text: &str) -> Vec<Range<usize>> {
    let mut mains = Vec::new();
    find_mains(root, text, false, &mut mains);
    if !mains.is_empty() {
        return mains;
    }
    named(root)
        .into_iter()
        .find(|n| n.kind() == "global_statement")
        .map(|n| n.start_byte()..n.start_byte())
        .into_iter()
        .collect()
}

fn find_mains(node: Node<'_>, text: &str, in_type: bool, out: &mut Vec<Range<usize>>) {
    for child in named(node) {
        match child.kind() {
            "namespace_declaration" | "file_scoped_namespace_declaration" | "declaration_list" => {
                find_mains(child, text, in_type, out)
            }
            "class_declaration" | "struct_declaration" | "record_declaration" => {
                if let Some(body) = child.child_by_field_name("body") {
                    find_mains(body, text, true, out);
                }
            }
            "method_declaration" if in_type => {
                let Some(name) = child.child_by_field_name("name") else {
                    continue;
                };
                let is_static = named(child)
                    .iter()
                    .any(|m| m.kind() == "modifier" && text.get(m.byte_range()) == Some("static"));
                if is_static && text.get(name.byte_range()) == Some("Main") {
                    out.push(name.byte_range());
                }
            }
            _ => {}
        }
    }
}

/// F#'s functions marked `[<EntryPoint>]`, in a module or at the top.
fn fsharp(root: Node<'_>, text: &str) -> Vec<Range<usize>> {
    let mut out = Vec::new();
    fsharp_in(root, text, &mut out);
    out
}

fn fsharp_in(node: Node<'_>, text: &str, out: &mut Vec<Range<usize>>) {
    for child in named(node) {
        match child.kind() {
            "named_module" | "module_defn" | "namespace" => fsharp_in(child, text, out),
            "declaration_expression" => {
                let parts = named(child);
                let marked = parts.iter().any(|p| {
                    p.kind() == "attributes"
                        && named(*p).iter().any(|a| {
                            let name = text.get(a.byte_range()).unwrap_or("");
                            let last = name.rsplit('.').next().unwrap_or("").trim();
                            last == "EntryPoint" || last == "EntryPointAttribute"
                        })
                });
                if !marked {
                    continue;
                }
                let name = parts
                    .iter()
                    .find(|p| p.kind() == "function_or_value_defn")
                    .and_then(|d| {
                        named(*d)
                            .into_iter()
                            .find(|n| n.kind() == "function_declaration_left")
                    })
                    .and_then(|left| left.named_child(0))
                    .filter(|n| n.kind() == "identifier");
                out.extend(name.map(|n| n.byte_range()));
            }
            _ => {}
        }
    }
}

/// Go's `func main()` in a file of `package main`: the function's name.
/// A `main` with parameters, results or type parameters is no program's
/// start (the compiler refuses it), nor is one in another package.
fn go(root: Node<'_>, text: &str) -> Vec<Range<usize>> {
    let children = named(root);
    let main_package = children
        .iter()
        .find(|n| n.kind() == "package_clause")
        .and_then(|clause| clause.named_child(0))
        .is_some_and(|name| &text[name.byte_range()] == "main");
    if !main_package {
        return Vec::new();
    }
    children
        .into_iter()
        .filter(|n| n.kind() == "function_declaration")
        .filter(|f| {
            let empty = f
                .child_by_field_name("parameters")
                .is_some_and(|p| p.named_child_count() == 0);
            empty
                && f.child_by_field_name("result").is_none()
                && f.child_by_field_name("type_parameters").is_none()
        })
        .filter_map(|f| f.child_by_field_name("name"))
        .filter(|name| &text[name.byte_range()] == "main")
        .map(|name| name.byte_range())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn points(language: Language, text: &str) -> Vec<String> {
        let tree = SyntaxTree::parse(language, text).unwrap();
        tree.entry_points(text)
            .into_iter()
            .map(|r| {
                if r.is_empty() {
                    format!("@{}", text[..r.start].lines().count())
                } else {
                    text[r].to_string()
                }
            })
            .collect()
    }

    #[test]
    fn csharps_main_is_a_static_main_in_a_type() {
        let text = "namespace N {\n  class P { static void Main(string[] a) {} void Main() {} }\n  static class Q { public static int Main() => 0; }\n  interface I { static void Main() {} }\n}\n";
        assert_eq!(points(Language::CSharp, text), ["Main", "Main"]);
        let scoped =
            "namespace N;\nrecord R { static async System.Threading.Tasks.Task Main() {} }\n";
        assert_eq!(points(Language::CSharp, scoped), ["Main"]);
        assert!(points(Language::CSharp, "class P { void Run() {} }\n").is_empty());
    }

    #[test]
    fn top_level_statements_start_at_the_first() {
        let text = "using System;\n\nConsole.WriteLine(1);\nint x = 2;\n";
        // The row of the first statement (the third line), at its start.
        assert_eq!(points(Language::CSharp, text), ["@2"]);
    }

    #[test]
    fn fsharps_entry_point_is_its_attributes_function() {
        let text =
            "module M\nopen System\n\nlet helper x = x\n\n[<EntryPoint>]\nlet main argv =\n    0\n";
        assert_eq!(points(Language::FSharp, text), ["main"]);
        let two = "[<EntryPoint; System.STAThread>]\nlet run _ = 0\n";
        assert_eq!(points(Language::FSharp, two), ["run"]);
        assert!(points(Language::FSharp, "[<Literal>]\nlet x = 1\n").is_empty());
    }

    #[test]
    fn gos_main_is_a_plain_main_in_package_main() {
        let text = "package main\n\nimport \"fmt\"\n\ntype T struct{}\n\nfunc (T) main() {}\n\nfunc helper() {}\n\nfunc main() {\n\tfmt.Println(1)\n}\n";
        assert_eq!(points(Language::Go, text), ["main"]);
        let library = "package shapes\n\nfunc main() {}\n";
        assert!(points(Language::Go, library).is_empty());
        let odd = "package main\n\nfunc main(a int) {}\nfunc main() int { return 0 }\n";
        assert!(points(Language::Go, odd).is_empty());
    }

    #[test]
    fn cs_main_is_a_top_level_main() {
        let text = "namespace x { int main() { return 1; } }\nint main(void) { return 0; }\n";
        assert_eq!(points(Language::Cpp, text), ["main"]);
        assert!(points(Language::Rust, "fn main() {}\n").is_empty());
    }
}
