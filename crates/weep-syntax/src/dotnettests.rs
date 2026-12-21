//! The tests a C# or F# file declares with the test frameworks'
//! attributes, read off the tree (the C# and F# pack's rung 3): for the
//! gutter's run icons, as `testcalls` does for JavaScript's `describe` and
//! `it` and `cctests` for C++'s macros.
//!
//! - A test is a method (C#), a module's function or a type's member (F#)
//!   that carries one of xUnit's `Fact` and `Theory`, NUnit's `Test`,
//!   `TestCase` and `TestCaseSource`, MSTest's `TestMethod` and
//!   `DataTestMethod` (by the attribute's last name, with or without
//!   `Attribute`, qualified or not: `[Xunit.Fact]`, `[<Fact>]`). Its title
//!   is its name as the framework names it (an F# name in double
//!   backticks without them).
//! - A group is a class, struct or record (C#), a module or a type (F#)
//!   with a test in it, at any depth. An outermost group's title is its
//!   full name with its namespace (`Demo.Tests.MathTests`, a top-level F#
//!   module's own dotted name); a group inside another is titled by its own
//!   name, as .NET nests types (`Outer+Inner` for the runner).
//! - Skipped: an xUnit `Skip = "..."` argument, or an `Ignore` attribute
//!   beside the test (NUnit's and MSTest's).
//!
//! A test's row in a run is the runner's full name, `<type>.<method>`
//! with a theory's or test case's arguments after it; the titles here are
//! what the runner's filter is made from (`weep_run::testing::dotnet`).

use crate::testcalls::TestCall;
use tree_sitter::Node;

/// The attributes that make a member a test, by their last name.
const TEST_ATTRIBUTES: [&str; 7] = [
    "Fact",
    "Theory",
    "Test",
    "TestCase",
    "TestCaseSource",
    "TestMethod",
    "DataTestMethod",
];

fn named(node: Node<'_>) -> Vec<Node<'_>> {
    let mut cursor = node.walk();
    node.named_children(&mut cursor).collect()
}

/// An attribute's last name without `Attribute`: `Xunit.FactAttribute`
/// as `Fact`.
fn last_name(name: &str) -> &str {
    let last = name.rsplit('.').next().unwrap_or(name).trim();
    last.strip_suffix("Attribute")
        .filter(|s| !s.is_empty())
        .unwrap_or(last)
}

/// What a member's attributes say: whether it is a test, whether skipped.
fn marks(attributes: &[(String, String)]) -> (bool, bool) {
    let test = attributes
        .iter()
        .any(|(name, _)| TEST_ATTRIBUTES.contains(&last_name(name)));
    let skipped = attributes.iter().any(|(name, text)| {
        let name = last_name(name);
        name == "Ignore"
            || (matches!(name, "Fact" | "Theory")
                && text.split(['(', ',']).skip(1).any(|arg| {
                    arg.trim_start()
                        .strip_prefix("Skip")
                        .is_some_and(|r| r.trim_start().starts_with('='))
                }))
    });
    (test, skipped)
}

/// An F# name without its double backticks.
fn unticked(name: &str) -> &str {
    name.strip_prefix("``")
        .and_then(|n| n.strip_suffix("``"))
        .unwrap_or(name)
}

fn joined(prefix: &str, name: &str) -> String {
    if prefix.is_empty() {
        name.to_string()
    } else {
        format!("{prefix}.{name}")
    }
}

/// A group's call, pushed before what is in it and taken away again when
/// nothing was.
fn open_group(
    out: &mut Vec<TestCall>,
    title: String,
    name: Node<'_>,
    item: Node<'_>,
    parent: Option<usize>,
) -> usize {
    out.push(TestCall {
        group: true,
        title,
        pattern: None,
        name_range: name.byte_range(),
        range: item.byte_range(),
        parent,
        skipped: false,
        only: false,
    });
    out.len() - 1
}

fn close_group(out: &mut Vec<TestCall>, at: usize) {
    if out.len() == at + 1 {
        out.pop();
    }
}

fn test_call(
    out: &mut Vec<TestCall>,
    title: &str,
    name: Node<'_>,
    item: Node<'_>,
    parent: Option<usize>,
    skipped: bool,
) {
    out.push(TestCall {
        group: false,
        title: title.to_string(),
        pattern: None,
        name_range: name.byte_range(),
        range: item.byte_range(),
        parent,
        skipped,
        only: false,
    });
}

// ---- C# ------------------------------------------------------------------------------

/// C#'s tests: methods with a test attribute in classes, structs and
/// records, through namespaces of both forms.
pub(crate) fn csharp(root: Node<'_>, text: &str) -> Vec<TestCall> {
    let mut out = Vec::new();
    cs_in(root, text, "", None, &mut out);
    out
}

fn cs_in(node: Node<'_>, text: &str, prefix: &str, parent: Option<usize>, out: &mut Vec<TestCall>) {
    // A file-scoped namespace names what follows it in the same list.
    let mut prefix = prefix.to_string();
    for child in named(node) {
        match child.kind() {
            "file_scoped_namespace_declaration" => {
                if let Some(name) = child.child_by_field_name("name") {
                    prefix = joined(&prefix, &text[name.byte_range()]);
                }
                cs_in(child, text, &prefix, parent, out);
            }
            "namespace_declaration" => {
                let inner = child
                    .child_by_field_name("name")
                    .map(|n| joined(&prefix, &text[n.byte_range()]))
                    .unwrap_or_else(|| prefix.clone());
                if let Some(body) = child.child_by_field_name("body") {
                    cs_in(body, text, &inner, parent, out);
                }
            }
            "class_declaration" | "struct_declaration" | "record_declaration" => {
                let (Some(name), Some(body)) = (
                    child.child_by_field_name("name"),
                    child.child_by_field_name("body"),
                ) else {
                    continue;
                };
                let own = &text[name.byte_range()];
                let title = match parent {
                    Some(_) => own.to_string(),
                    None => joined(&prefix, own),
                };
                let at = open_group(out, title, name, child, parent);
                cs_in(body, text, &prefix, Some(at), out);
                close_group(out, at);
            }
            "method_declaration" if parent.is_some() => {
                let Some(name) = child.child_by_field_name("name") else {
                    continue;
                };
                let attributes: Vec<(String, String)> = named(child)
                    .into_iter()
                    .filter(|n| n.kind() == "attribute_list")
                    .flat_map(named)
                    .filter(|a| a.kind() == "attribute")
                    .filter_map(|a| {
                        let name = a.child_by_field_name("name")?;
                        Some((
                            text[name.byte_range()].to_string(),
                            text[a.byte_range()].to_string(),
                        ))
                    })
                    .collect();
                let (test, skipped) = marks(&attributes);
                if test {
                    test_call(out, &text[name.byte_range()], name, child, parent, skipped);
                }
            }
            "declaration_list" => cs_in(child, text, &prefix, parent, out),
            _ => {}
        }
    }
}

// ---- F# ------------------------------------------------------------------------------

/// F#'s tests: functions with a test attribute in modules, members with
/// one in types.
pub(crate) fn fsharp(root: Node<'_>, text: &str) -> Vec<TestCall> {
    let mut out = Vec::new();
    fs_in(root, text, "", None, &mut out);
    out
}

/// The attributes of an `attributes` node: each one's name and text.
fn fs_attributes(node: Node<'_>, text: &str) -> Vec<(String, String)> {
    named(node)
        .into_iter()
        .filter(|n| n.kind() == "attributes")
        .flat_map(named)
        .filter(|a| a.kind() == "attribute")
        .filter_map(|a| {
            let name = named(a).into_iter().find(|n| n.kind() == "simple_type")?;
            Some((
                text[name.byte_range()].to_string(),
                text[a.byte_range()].to_string(),
            ))
        })
        .collect()
}

fn fs_in(node: Node<'_>, text: &str, prefix: &str, parent: Option<usize>, out: &mut Vec<TestCall>) {
    for child in named(node) {
        match child.kind() {
            "namespace" => {
                let inner = named(child)
                    .into_iter()
                    .find(|n| n.kind() == "long_identifier")
                    .map(|n| joined(prefix, &text[n.byte_range()]))
                    .unwrap_or_else(|| prefix.to_string());
                fs_in(child, text, &inner, parent, out);
            }
            "named_module" => {
                let Some(name) = child.child_by_field_name("name") else {
                    continue;
                };
                let title = joined(prefix, &text[name.byte_range()]);
                let at = open_group(out, title, name, child, parent);
                fs_in(child, text, prefix, Some(at), out);
                close_group(out, at);
            }
            "module_defn" | "type_definition" => {
                let name = if child.kind() == "module_defn" {
                    named(child).into_iter().find(|n| n.kind() == "identifier")
                } else {
                    named(child)
                        .into_iter()
                        .flat_map(named)
                        .find(|n| n.kind() == "type_name")
                        .and_then(|t| t.child_by_field_name("type_name"))
                };
                let Some(name) = name else { continue };
                let own = unticked(&text[name.byte_range()]);
                let title = match parent {
                    Some(_) => own.to_string(),
                    None => joined(prefix, own),
                };
                let at = open_group(out, title, name, child, parent);
                fs_in(child, text, prefix, Some(at), out);
                close_group(out, at);
            }
            // A type's body: its members, and their lists.
            "anon_type_defn"
            | "type_extension_elements"
            | "record_type_defn"
            | "union_type_defn"
            | "class_type_defn" => fs_in(child, text, prefix, parent, out),
            "declaration_expression" if parent.is_some() => {
                let (test, skipped) = marks(&fs_attributes(child, text));
                if !test {
                    continue;
                }
                let name = named(child)
                    .into_iter()
                    .find(|p| p.kind() == "function_or_value_defn")
                    .and_then(|d| {
                        named(d)
                            .into_iter()
                            .find(|n| n.kind() == "function_declaration_left")
                    })
                    .and_then(|left| left.named_child(0))
                    .filter(|n| n.kind() == "identifier");
                if let Some(name) = name {
                    let title = unticked(&text[name.byte_range()]);
                    test_call(out, title, name, child, parent, skipped);
                }
            }
            "member_defn" if parent.is_some() => {
                let (test, skipped) = marks(&fs_attributes(child, text));
                if !test {
                    continue;
                }
                let name = named(child)
                    .into_iter()
                    .find(|n| n.kind() == "method_or_prop_defn")
                    .and_then(|m| m.child_by_field_name("name"))
                    .and_then(|p| p.child_by_field_name("method"));
                if let Some(name) = name {
                    let title = unticked(&text[name.byte_range()]);
                    test_call(out, title, name, child, parent, skipped);
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::structure::SyntaxTree;
    use crate::testcalls::titles;
    use crate::Language;

    /// Each call as `group|test titles... [skipped] @name`, titles parted
    /// by ` > `.
    fn seen(language: Language, text: &str) -> Vec<String> {
        let tree = SyntaxTree::parse(language, text).unwrap();
        let calls = tree.test_calls(text);
        calls
            .iter()
            .enumerate()
            .map(|(i, call)| {
                let path: Vec<&str> = titles(&calls, i).into_iter().map(|(t, _)| t).collect();
                format!(
                    "{} {}{} @{}",
                    if call.group { "group" } else { "test" },
                    path.join(" > "),
                    if call.skipped { " skipped" } else { "" },
                    &text[call.name_range.clone()]
                )
            })
            .collect()
    }

    #[test]
    fn csharps_tests_are_attributed_methods_in_their_types() {
        let text = r#"using Xunit;
namespace Demo.X;

public class MathTests
{
    [Fact]
    public void Adds() { }
    [Fact(Skip = "not today")]
    public void Skipped() { }
    [Theory, InlineData(1)]
    public void Even(int a) { }
    public void Helper() { }
    [Xunit.FactAttribute]
    public void Qualified() { }
    public class Inner { [Fact] public void Nested() { } }
    public class NoTests { public void Plain() { } }
}
"#;
        assert_eq!(
            seen(Language::CSharp, text),
            [
                "group Demo.X.MathTests @MathTests",
                "test Demo.X.MathTests > Adds @Adds",
                "test Demo.X.MathTests > Skipped skipped @Skipped",
                "test Demo.X.MathTests > Even @Even",
                "test Demo.X.MathTests > Qualified @Qualified",
                "group Demo.X.MathTests > Inner @Inner",
                "test Demo.X.MathTests > Inner > Nested @Nested",
            ]
        );
    }

    #[test]
    fn nunits_and_mstests_attributes_in_block_namespaces() {
        let text = r#"namespace Outer { namespace Demo.N {
[TestFixture]
public class Cases
{
    [Test] public void A() { }
    [TestCase(1, 2)] [TestCase(2, 3)] public void B(int a, int b) { }
    [Test, Ignore("later")] public void C() { }
}
[TestClass]
public sealed class M
{
    [TestMethod] public void D() { }
    [DataTestMethod][DataRow(1)] public void E(int a) { }
}
} }
public record NotInANamespace { [Test] public void F() { } }
"#;
        assert_eq!(
            seen(Language::CSharp, text),
            [
                "group Outer.Demo.N.Cases @Cases",
                "test Outer.Demo.N.Cases > A @A",
                "test Outer.Demo.N.Cases > B @B",
                "test Outer.Demo.N.Cases > C skipped @C",
                "group Outer.Demo.N.M @M",
                "test Outer.Demo.N.M > D @D",
                "test Outer.Demo.N.M > E @E",
                "group NotInANamespace @NotInANamespace",
                "test NotInANamespace > F @F",
            ]
        );
        assert!(seen(Language::CSharp, "class P { static void Main() {} }").is_empty());
    }

    #[test]
    fn fsharps_tests_are_attributed_functions_and_members() {
        let text = r#"module Demo.XFs.Tests

open Xunit

[<Fact>]
let ``adds two`` () = Assert.Equal(2, 1 + 1)

[<Fact(Skip = "not today")>]
let skipped () = ()

[<Theory; InlineData(1)>]
let even (n: int) = ()

let helper () = ()

module Inner =
    [<Xunit.Fact>]
    let nested () = ()

type Holder() =
    [<Fact>]
    member _.``in a class`` () = Assert.True(true)
"#;
        assert_eq!(
            seen(Language::FSharp, text),
            [
                "group Demo.XFs.Tests @Demo.XFs.Tests",
                "test Demo.XFs.Tests > adds two @``adds two``",
                "test Demo.XFs.Tests > skipped skipped @skipped",
                "test Demo.XFs.Tests > even @even",
                "group Demo.XFs.Tests > Inner @Inner",
                "test Demo.XFs.Tests > Inner > nested @nested",
                "group Demo.XFs.Tests > Holder @Holder",
                "test Demo.XFs.Tests > Holder > in a class @``in a class``",
            ]
        );
    }

    #[test]
    fn fsharps_namespaces_name_their_modules_and_types() {
        let text = r#"namespace Demo.Ns

open NUnit.Framework

module Tests =
    [<Test>]
    let one () = ()

    [<Test; Ignore("later")>]
    let two () = ()

type Holder() =
    [<TestCase(1)>]
    member this.Other(n: int) = ()
"#;
        assert_eq!(
            seen(Language::FSharp, text),
            [
                "group Demo.Ns.Tests @Tests",
                "test Demo.Ns.Tests > one @one",
                "test Demo.Ns.Tests > two skipped @two",
                "group Demo.Ns.Holder @Holder",
                "test Demo.Ns.Holder > Other @Other",
            ]
        );
    }
}
