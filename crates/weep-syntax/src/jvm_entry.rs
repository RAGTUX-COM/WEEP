//! Java's and Kotlin's entry points (the Java and Kotlin pack's rung 2,
//! `docs/java.md`, "Rung 2: run"), and the class a run starts.
//!
//! - Java: a method `main` returning `void`, not `private`, taking nothing
//!   or one `String[]` (`String...`), as Java 25's launch protocol finds it
//!   (JEP 512): `static` in a class, an interface, an enum or a record, or
//!   an instance method of a class; or a `void main()` at a compact source
//!   file's top level. The mains of one type only: the first top-level type
//!   that has one, since a run starts one class (`java <file>` the first
//!   class of its file). A nested type's `main` gets none.
//! - Kotlin: a top-level `fun main()` or `fun main(args: Array<String>)`
//!   (`vararg args: String`, `suspend` too) with no receiver and no type
//!   parameters, whose class is the file's facade (`AppKt` for `App.kt`,
//!   or the name `@file:JvmName` gives it); else a `@JvmStatic fun main` in
//!   an `object` or a class's `companion object`.
//!
//! [`SyntaxTree::main_class`] names the class those icons start, as the
//! JVM takes it (`pkg.App`, `pkg.AppKt`).

use crate::structure::SyntaxTree;
use crate::Language;
use std::ops::Range;
use tree_sitter::Node;

fn named(node: Node<'_>) -> Vec<Node<'_>> {
    let mut cursor = node.walk();
    node.named_children(&mut cursor).collect()
}

fn text_of<'t>(node: Node<'_>, text: &'t str) -> &'t str {
    text.get(node.byte_range()).unwrap_or("")
}

/// The words of a declaration's `modifiers`.
fn modifiers<'t>(node: Node<'_>, text: &'t str) -> Vec<&'t str> {
    named(node)
        .into_iter()
        .find(|c| c.kind() == "modifiers")
        .map(|m| text_of(m, text).split_whitespace().collect())
        .unwrap_or_default()
}

/// A Java entry point found: the `main`'s name and the type it is in
/// (`None` at a compact source file's top level).
struct JavaMain<'t> {
    name: Range<usize>,
    owner: Option<&'t str>,
}

/// Whether a Java method is a `main` the launcher starts, in a type of
/// `kind` (`None` at the file's top level).
fn java_main(method: Node<'_>, text: &str, kind: Option<&str>) -> bool {
    let name = method.child_by_field_name("name");
    if name.is_none_or(|n| text_of(n, text) != "main") {
        return false;
    }
    let void = method
        .child_by_field_name("type")
        .is_some_and(|t| t.kind() == "void_type");
    if !void || method.child_by_field_name("type_parameters").is_some() {
        return false;
    }
    let words = modifiers(method, text);
    if words.contains(&"private") || words.contains(&"abstract") {
        return false;
    }
    let is_static = words.contains(&"static");
    // An instance `main` needs an instance the launcher can make: a
    // class's, or a compact file's own.
    let instance_ok = matches!(kind, None | Some("class_declaration"));
    if !is_static && !instance_ok {
        return false;
    }
    let Some(params) = method.child_by_field_name("parameters") else {
        return false;
    };
    let params = named(params);
    match params.as_slice() {
        [] => true,
        [one] => java_string_array(*one, text),
        _ => false,
    }
}

/// `String[] args`, `String args[]`, `String... args`, `final String[] a`.
fn java_string_array(param: Node<'_>, text: &str) -> bool {
    let string = |t: Node<'_>| {
        let name = text_of(t, text);
        name == "String" || name == "java.lang.String"
    };
    match param.kind() {
        "formal_parameter" => {
            let Some(ty) = param.child_by_field_name("type") else {
                return false;
            };
            if ty.kind() == "array_type" {
                let element = ty.child_by_field_name("element");
                let dims = ty
                    .child_by_field_name("dimensions")
                    .map(|d| text_of(d, text).matches('[').count());
                element.is_some_and(string) && dims == Some(1)
            } else {
                // `String args[]`: the dimensions on the name.
                let dims = param
                    .child_by_field_name("dimensions")
                    .map(|d| text_of(d, text).matches('[').count());
                string(ty) && dims == Some(1)
            }
        }
        "spread_parameter" => named(param)
            .into_iter()
            .find(|c| c.kind() != "modifiers" && c.kind() != "variable_declarator")
            .is_some_and(string),
        _ => false,
    }
}

const JAVA_TYPES: &[&str] = &[
    "class_declaration",
    "interface_declaration",
    "enum_declaration",
    "record_declaration",
];

/// Java's entry points: the mains of the first top-level type with one,
/// else a compact source file's top-level `main`.
fn java_mains<'t>(root: Node<'_>, text: &'t str) -> Vec<JavaMain<'t>> {
    let top = named(root);
    for ty in top.iter().filter(|n| JAVA_TYPES.contains(&n.kind())) {
        let Some(body) = ty.child_by_field_name("body") else {
            continue;
        };
        let mut members = named(body);
        // An enum's methods sit after its constants.
        if let Some(more) = members
            .iter()
            .find(|m| m.kind() == "enum_body_declarations")
        {
            members = named(*more);
        }
        let owner = ty.child_by_field_name("name").map(|n| text_of(n, text));
        let found: Vec<JavaMain<'t>> = members
            .into_iter()
            .filter(|m| m.kind() == "method_declaration")
            .filter(|m| java_main(*m, text, Some(ty.kind())))
            .filter_map(|m| m.child_by_field_name("name"))
            .map(|name| JavaMain {
                name: name.byte_range(),
                owner,
            })
            .collect();
        if !found.is_empty() {
            return found;
        }
    }
    top.into_iter()
        .filter(|m| m.kind() == "method_declaration")
        .filter(|m| java_main(*m, text, None))
        .filter_map(|m| m.child_by_field_name("name"))
        .map(|name| JavaMain {
            name: name.byte_range(),
            owner: None,
        })
        .collect()
}

pub(super) fn java(root: Node<'_>, text: &str) -> Vec<Range<usize>> {
    java_mains(root, text).into_iter().map(|m| m.name).collect()
}

/// A Kotlin entry point found: the `main`'s name and the class the JVM
/// starts for it (`None`: the file's facade).
struct KotlinMain<'t> {
    name: Range<usize>,
    owner: Option<&'t str>,
}

/// Whether a Kotlin function is a `main`: no receiver, no type
/// parameters, no result but `Unit`, and nothing or one array of strings
/// to take.
fn kotlin_main(function: Node<'_>, text: &str) -> bool {
    let Some(name) = function.child_by_field_name("name") else {
        return false;
    };
    if text_of(name, text) != "main" {
        return false;
    }
    let parts = named(function);
    let Some(params) = parts
        .iter()
        .find(|p| p.kind() == "function_value_parameters")
    else {
        return false;
    };
    // A receiver (`fun Int.main()`) or type parameters stand before the
    // name; a result after the parameters.
    let before = parts
        .iter()
        .any(|p| p.end_byte() <= name.start_byte() && p.kind() != "modifiers");
    if before {
        return false;
    }
    let result = parts
        .iter()
        .filter(|p| p.start_byte() >= params.end_byte())
        .find(|p| p.kind() != "function_body" && p.kind() != "type_constraints");
    if result.is_some_and(|r| text_of(*r, text) != "Unit") {
        return false;
    }
    let inside = named(*params);
    let vararg = inside.iter().any(|p| {
        p.kind() == "parameter_modifiers"
            && text_of(*p, text).split_whitespace().any(|w| w == "vararg")
    });
    let taken: Vec<Node<'_>> = inside
        .into_iter()
        .filter(|p| p.kind() == "parameter")
        .collect();
    match taken.as_slice() {
        [] => true,
        [one] => {
            let ty = named(*one).into_iter().find(|c| c.kind() != "identifier");
            let ty = ty.map(|t| text_of(t, text).split_whitespace().collect::<String>());
            match ty.as_deref() {
                Some("Array<String>") | Some("kotlin.Array<String>") => !vararg,
                Some("String") | Some("kotlin.String") => vararg,
                _ => false,
            }
        }
        _ => false,
    }
}

/// Whether a declaration carries the annotation `@JvmStatic`.
fn jvm_static(node: Node<'_>, text: &str) -> bool {
    modifiers(node, text)
        .iter()
        .any(|w| *w == "@JvmStatic" || *w == "@kotlin.jvm.JvmStatic")
}

fn kotlin_mains<'t>(root: Node<'_>, text: &'t str) -> Vec<KotlinMain<'t>> {
    let top = named(root);
    let facade: Vec<KotlinMain<'t>> = top
        .iter()
        .filter(|n| n.kind() == "function_declaration")
        .filter(|f| kotlin_main(**f, text))
        .filter_map(|f| f.child_by_field_name("name"))
        .map(|name| KotlinMain {
            name: name.byte_range(),
            owner: None,
        })
        .collect();
    if !facade.is_empty() {
        return facade;
    }
    for decl in top
        .iter()
        .filter(|n| matches!(n.kind(), "object_declaration" | "class_declaration"))
    {
        let owner = decl.child_by_field_name("name").map(|n| text_of(n, text));
        let Some(body) = named(*decl).into_iter().find(|c| c.kind() == "class_body") else {
            continue;
        };
        let members = if decl.kind() == "object_declaration" {
            named(body)
        } else {
            named(body)
                .into_iter()
                .filter(|c| c.kind() == "companion_object")
                .filter_map(|c| named(c).into_iter().find(|b| b.kind() == "class_body"))
                .flat_map(named)
                .collect()
        };
        let found: Vec<KotlinMain<'t>> = members
            .into_iter()
            .filter(|f| f.kind() == "function_declaration")
            .filter(|f| jvm_static(*f, text) && kotlin_main(*f, text))
            .filter_map(|f| f.child_by_field_name("name"))
            .map(|name| KotlinMain {
                name: name.byte_range(),
                owner: owner.or(Some("")),
            })
            .collect();
        if !found.is_empty() {
            return found;
        }
    }
    Vec::new()
}

pub(super) fn kotlin(root: Node<'_>, text: &str) -> Vec<Range<usize>> {
    kotlin_mains(root, text)
        .into_iter()
        .map(|m| m.name)
        .collect()
}

/// A Kotlin file's facade class: `@file:JvmName("X")`'s name, else the
/// file's stem with its first letter upper case, characters no Java name
/// takes as `_`, and `Kt` after it (`main.kt` is `MainKt`).
fn kotlin_facade(root: Node<'_>, text: &str, stem: &str) -> String {
    let named_by = named(root)
        .into_iter()
        .filter(|n| n.kind() == "file_annotation")
        .find_map(|a| {
            let body = text_of(a, text);
            let after = body.split_once("JvmName")?.1;
            let quoted = after.split_once('"')?.1;
            let name = quoted.split_once('"')?.0;
            (!name.is_empty()).then(|| name.to_string())
        });
    if let Some(name) = named_by {
        return name;
    }
    let mut out = String::new();
    for (i, c) in stem.chars().enumerate() {
        let c = if c.is_alphanumeric() || c == '_' || c == '$' {
            c
        } else {
            '_'
        };
        if i == 0 {
            out.extend(c.to_uppercase());
        } else {
            out.push(c);
        }
    }
    out.push_str("Kt");
    out
}

/// The package a file declares, `None` in the unnamed package.
fn package(root: Node<'_>, text: &str, language: Language) -> Option<String> {
    let kind = match language {
        Language::Java => "package_declaration",
        _ => "package_header",
    };
    let clause = named(root).into_iter().find(|n| n.kind() == kind)?;
    let name = named(clause).into_iter().find(|n| {
        matches!(
            n.kind(),
            "scoped_identifier" | "identifier" | "qualified_identifier"
        )
    })?;
    let name: String = text_of(name, text).split_whitespace().collect();
    (!name.is_empty()).then_some(name)
}

impl SyntaxTree {
    /// The class a run icon on this Java or Kotlin file's entry points
    /// starts, by its binary name (`pkg.App`, `pkg.AppKt`, `App` for a
    /// compact source file); `file_stem` is the file's name without its
    /// extension. `None` where the file has no entry point, or for another
    /// language.
    pub fn main_class(&self, text: &str, file_stem: &str) -> Option<String> {
        let root = self.tree().root_node();
        let language = self.language();
        let simple = match language {
            Language::Java => {
                let first = java_mains(root, text).into_iter().next()?;
                match first.owner {
                    Some(owner) => owner.to_string(),
                    // A compact source file's class is named by its file
                    // and is in no package.
                    None => return Some(file_stem.to_string()),
                }
            }
            Language::Kotlin => {
                let first = kotlin_mains(root, text).into_iter().next()?;
                match first.owner {
                    Some(owner) if !owner.is_empty() => owner.to_string(),
                    Some(_) => return None,
                    None => kotlin_facade(root, text, file_stem),
                }
            }
            _ => return None,
        };
        Some(match package(root, text, language) {
            Some(package) => format!("{package}.{simple}"),
            None => simple,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn points(language: Language, text: &str) -> Vec<String> {
        let tree = SyntaxTree::parse(language, text).unwrap();
        tree.entry_points(text)
            .into_iter()
            .map(|r| format!("{}@{}", &text[r.clone()], text[..r.start].lines().count()))
            .collect()
    }

    fn class(language: Language, text: &str, stem: &str) -> Option<String> {
        SyntaxTree::parse(language, text)
            .unwrap()
            .main_class(text, stem)
    }

    #[test]
    fn javas_mains_are_the_launchers() {
        let text = "package a.b;\nimport x.Y;\npublic class App {\n  public static void main(String[] args) {}\n  static void main(String... a) {}\n  void main() {}\n  private void main() {}\n  int main() { return 0; }\n  static void main(int[] a) {}\n  static void main(String[][] a) {}\n  static void main(String a, String b) {}\n  static void main(String args[]) {}\n  static <T> void main() {}\n  static class In { public static void main(String[] a) {} }\n}\nclass Second { public static void main(String[] a) {} }\n";
        // Lines are 1-based here: the class's four that the launcher takes.
        assert_eq!(
            points(Language::Java, text),
            ["main@4", "main@5", "main@6", "main@12"]
        );
        assert_eq!(
            class(Language::Java, text, "App").as_deref(),
            Some("a.b.App")
        );
    }

    #[test]
    fn an_interface_an_enum_and_a_record_take_a_static_main() {
        let text = "interface I { void main(); static void main(String[] a) {} }\n";
        assert_eq!(points(Language::Java, text), ["main@1"]);
        assert_eq!(class(Language::Java, text, "I").as_deref(), Some("I"));
        let text = "enum E { A; void main() {} public static void main(String[] a) {} }\n";
        assert_eq!(points(Language::Java, text), ["main@1"]);
        let text = "record R(int x) { void main() {} }\n";
        assert!(points(Language::Java, text).is_empty());
        let text = "abstract class A { abstract void main(); }\n";
        assert!(points(Language::Java, text).is_empty());
        assert_eq!(class(Language::Java, text, "A"), None);
    }

    #[test]
    fn a_later_type_has_the_mains_when_the_first_has_none() {
        let text = "package p;\nclass Helper { int x() { return 1; } }\npublic class Main {\n  public static void main(String[] args) {}\n}\n";
        assert_eq!(points(Language::Java, text), ["main@4"]);
        assert_eq!(
            class(Language::Java, text, "Main").as_deref(),
            Some("p.Main")
        );
    }

    #[test]
    fn a_compact_source_files_main_is_its_own() {
        let text =
            "void main() {\n  IO.println(greeting());\n}\nString greeting() { return \"hi\"; }\n";
        assert_eq!(points(Language::Java, text), ["main@1"]);
        assert_eq!(
            class(Language::Java, text, "Hello").as_deref(),
            Some("Hello")
        );
        let library = "String greeting() { return \"hi\"; }\n";
        assert!(points(Language::Java, library).is_empty());
    }

    #[test]
    fn kotlins_main_is_a_top_level_function_of_the_facade() {
        let text = "package a.b\n\nfun main() {}\nfun main(args: Array<String>) {}\nsuspend fun main(vararg a: String) {}\nfun Int.main() {}\nfun <T> main() {}\nfun main(a: Int) {}\nfun main(): Int = 0\nfun main(a: Array<String>, b: Int) {}\nfun main(vararg a: Int) {}\nclass C { fun main() {} }\n";
        assert_eq!(
            points(Language::Kotlin, text),
            ["main@3", "main@4", "main@5"]
        );
        assert_eq!(
            class(Language::Kotlin, text, "app").as_deref(),
            Some("a.b.AppKt")
        );
        assert_eq!(
            class(Language::Kotlin, "fun main() {}\n", "my-tool").as_deref(),
            Some("My_toolKt")
        );
        let named = "@file:JvmName(\"Runner\")\npackage a.b\n\nfun main() {}\n";
        assert_eq!(
            class(Language::Kotlin, named, "App").as_deref(),
            Some("a.b.Runner")
        );
    }

    #[test]
    fn kotlins_jvm_static_main_in_an_object_or_a_companion() {
        let text = "package p\n\nobject O {\n  @JvmStatic fun main(args: Array<String>) {}\n  fun main() {}\n}\n";
        assert_eq!(points(Language::Kotlin, text), ["main@4"]);
        assert_eq!(class(Language::Kotlin, text, "O").as_deref(), Some("p.O"));
        let text = "class C {\n  fun main() {}\n  companion object {\n    @JvmStatic\n    fun main(args: Array<String>) {}\n  }\n}\n";
        assert_eq!(points(Language::Kotlin, text), ["main@5"]);
        assert_eq!(class(Language::Kotlin, text, "C").as_deref(), Some("C"));
        let text =
            "class C {\n  companion object {\n    fun main(args: Array<String>) {}\n  }\n}\n";
        assert!(points(Language::Kotlin, text).is_empty());
    }
}
