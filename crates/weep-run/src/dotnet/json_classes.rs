//! Paste JSON as classes or records (the C# and F# pack's rung 6,
//! `docs/csharp.md`, "Rung 6: IL, traces, JSON, the test jump";
//! `weep/dotnet/paste-json-as-classes` and `...-as-records`): C# types
//! for a JSON value, as System.Text.Json reads it. WEEP's own rules,
//! after the behaviour of the IDEs' action (Rider's, probed statically: two
//! actions, classes and records); no word or form of theirs.
//!
//! - **The root**: an object is the type `Root`; an array is read as its
//!   items, an object's items the type `Root`. A number, string, `true`,
//!   `false` or `null` alone gives nothing to make a type of.
//! - **Properties**, in the JSON's order: the key made a C# name in
//!   PascalCase (`first_name`, `first-name` and `firstName` as `FirstName`;
//!   a key that starts with a digit gets `_` before it; one named as its
//!   type gets `Value` after it). Where the name is not the key, a
//!   `[JsonPropertyName("<key>")]` keeps the key (System.Text.Json matches
//!   names by case by default), and the paste needs
//!   `using System.Text.Json.Serialization;` ([`Generated::usings`]).
//! - **Types**: a string `string`; a whole number `int` where every value
//!   seen fits one, else `long`; a number with a fraction or an exponent
//!   `double` (a whole one beside it too); `true` and `false` `bool`; an
//!   object a type of its own named by its property (an array's item by
//!   its property made singular: `items` gives `Item`, `categories`
//!   `Category`), a name taken twice getting a number; an array `T[]` of
//!   its items' type merged (an empty one `object[]`). A value that is
//!   `null` somewhere, or a property some of an array's objects lack, is
//!   nullable (`string?`, `int?`); `null` alone is `object?`. Objects of one
//!   array merge into one type with every property any of them has.
//! - **Classes**: `public <type> <Name> { get; set; }`, a reference type
//!   that is never null initialised so a nullable context does not warn
//!   (`= "";`, `= new();`, `= [];`, the last C# 12's).
//! - **Records**: positional (`public record Root(string Name, int[]
//!   Values);`), the attribute aimed at the property (`[property:
//!   JsonPropertyName("name")]`).
//!
//! Types come out outermost first, a blank line between them, each line
//! indented by the caller's unit after the first level.

use serde_json::Value;

/// Which kind of type the paste makes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shape {
    Classes,
    Records,
}

/// What a paste inserts: the types, and the namespaces they need that the
/// file may lack.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Generated {
    pub code: String,
    pub usings: Vec<&'static str>,
}

/// The namespace of `JsonPropertyName`.
pub const SERIALIZATION: &str = "System.Text.Json.Serialization";

/// The root type's name.
pub const ROOT: &str = "Root";

/// The C# types for the JSON `text` as `shape`, each level indented by
/// `indent`. The error says why there is nothing to make.
pub fn to_csharp(text: &str, shape: Shape, indent: &str) -> Result<Generated, String> {
    // estimate: the words.
    let value: Value = serde_json::from_str(text.trim())
        .map_err(|e| format!("The clipboard holds no JSON: {e}"))?;
    let root = match &value {
        Value::Object(_) => Kind::of(&value),
        Value::Array(items) => match items
            .iter()
            .fold(Kind::Unknown, |k, v| k.merge(Kind::of(v)))
        {
            kind @ Kind::Object(_) => kind,
            _ => return Err("The JSON array holds no object to make a type of".to_string()),
        },
        _ => return Err("The JSON is no object or array of objects".to_string()),
    };
    let Kind::Object(fields) = root else {
        unreachable!("the root is an object");
    };
    let mut types = Types::default();
    types.declare(ROOT, fields);
    let mut code = String::new();
    let mut usings = Vec::new();
    for (i, ty) in types.done.iter().enumerate() {
        if i > 0 {
            code.push('\n');
        }
        let (text, renamed) = match shape {
            Shape::Classes => class_text(ty, indent),
            Shape::Records => record_text(ty, indent),
        };
        code.push_str(&text);
        if renamed && !usings.contains(&SERIALIZATION) {
            usings.push(SERIALIZATION);
        }
    }
    Ok(Generated { code, usings })
}

/// What a JSON value's type is, as far as the values seen tell.
#[derive(Clone, Debug, PartialEq)]
enum Kind {
    /// Nothing seen yet (an empty array's items).
    Unknown,
    Null,
    Bool,
    Int,
    Long,
    Double,
    String,
    /// Mixed kinds no C# type but `object` holds.
    Any,
    Array(Box<Kind>),
    /// The properties in order: each one's kind, and whether some object
    /// lacked it.
    Object(Vec<Field>),
    /// A kind that was `null` somewhere.
    Nullable(Box<Kind>),
}

#[derive(Clone, Debug, PartialEq)]
struct Field {
    key: String,
    kind: Kind,
    missing: bool,
}

impl Kind {
    fn of(value: &Value) -> Kind {
        match value {
            Value::Null => Kind::Null,
            Value::Bool(_) => Kind::Bool,
            // A whole number past `long` (a `u64`) is read as a double,
            // as System.Text.Json would refuse it into a `long`.
            Value::Number(n) => match n.as_i64() {
                Some(i) if i32::try_from(i).is_ok() => Kind::Int,
                Some(_) => Kind::Long,
                None => Kind::Double,
            },
            Value::String(_) => Kind::String,
            Value::Array(items) => Kind::Array(Box::new(
                items
                    .iter()
                    .fold(Kind::Unknown, |k, v| k.merge(Kind::of(v))),
            )),
            Value::Object(map) => Kind::Object(
                map.iter()
                    .map(|(key, v)| Field {
                        key: key.clone(),
                        kind: Kind::of(v),
                        missing: false,
                    })
                    .collect(),
            ),
        }
    }

    fn nullable(self) -> Kind {
        match self {
            Kind::Nullable(_) | Kind::Null => self,
            Kind::Unknown => Kind::Null,
            other => Kind::Nullable(Box::new(other)),
        }
    }

    /// The kind that holds both.
    fn merge(self, other: Kind) -> Kind {
        use Kind::*;
        match (self, other) {
            (Unknown, k) | (k, Unknown) => k,
            (Null, Null) => Null,
            (Null, k) | (k, Null) => k.nullable(),
            (Nullable(a), Nullable(b)) => a.merge(*b).nullable(),
            (Nullable(a), k) | (k, Nullable(a)) => a.merge(k).nullable(),
            (Int, Int) => Int,
            (Int | Long, Int | Long) => Long,
            (Int | Long | Double, Int | Long | Double) => Double,
            (Bool, Bool) => Bool,
            (String, String) => String,
            (Array(a), Array(b)) => Array(Box::new(a.merge(*b))),
            (Object(a), Object(b)) => Object(merge_fields(a, b)),
            _ => Any,
        }
    }
}

/// Two objects' properties as one type's: those of both in the first's
/// order, then the second's new ones; one either lacks is marked missing.
fn merge_fields(a: Vec<Field>, b: Vec<Field>) -> Vec<Field> {
    let mut out: Vec<Field> = Vec::new();
    let mut b = b;
    for mut field in a {
        match b.iter().position(|f| f.key == field.key) {
            Some(i) => {
                let other = b.remove(i);
                field.kind = field.kind.merge(other.kind);
                field.missing |= other.missing;
            }
            None => field.missing = true,
        }
        out.push(field);
    }
    out.extend(b.into_iter().map(|mut f| {
        f.missing = true;
        f
    }));
    out
}

/// A type to write: its name and its properties' names, types and keys.
struct Type {
    name: String,
    props: Vec<Prop>,
}

struct Prop {
    name: String,
    key: String,
    /// The C# type.
    ty: String,
    /// What a class's property starts as (`""`, `new()`, `[]`), where it
    /// is a reference type never null.
    init: Option<&'static str>,
}

#[derive(Default)]
struct Types {
    done: Vec<Type>,
    taken: Vec<String>,
}

impl Types {
    /// A name of its own for a type wanted as `wanted`.
    fn fresh(&mut self, wanted: &str) -> String {
        let mut name = wanted.to_string();
        let mut n = 2;
        while self.taken.contains(&name) {
            name = format!("{wanted}{n}");
            n += 1;
        }
        self.taken.push(name.clone());
        name
    }

    /// The type `wanted` of these properties, and the ones inside it;
    /// its name as given.
    fn declare(&mut self, wanted: &str, fields: Vec<Field>) -> String {
        let name = self.fresh(wanted);
        let at = self.done.len();
        self.done.push(Type {
            name: name.clone(),
            props: Vec::new(),
        });
        let mut used: Vec<String> = Vec::new();
        let mut props = Vec::new();
        for field in fields {
            let mut prop_name = pascal(&field.key);
            if prop_name == name {
                prop_name.push_str("Value");
            }
            let base = prop_name.clone();
            let mut n = 2;
            while used.contains(&prop_name) {
                prop_name = format!("{base}{n}");
                n += 1;
            }
            used.push(prop_name.clone());
            let kind = if field.missing {
                field.kind.nullable()
            } else {
                field.kind
            };
            let (ty, init) = self.type_of(&kind, &prop_name);
            props.push(Prop {
                name: prop_name,
                key: field.key,
                ty,
                init,
            });
        }
        self.done[at].props = props;
        name
    }

    /// The C# type of `kind` for the property `prop`, and a class
    /// property's start where it is a reference type never null.
    fn type_of(&mut self, kind: &Kind, prop: &str) -> (String, Option<&'static str>) {
        match kind {
            Kind::Unknown | Kind::Null => ("object?".to_string(), None),
            Kind::Any => ("object".to_string(), Some("new()")),
            Kind::Bool => ("bool".to_string(), None),
            Kind::Int => ("int".to_string(), None),
            Kind::Long => ("long".to_string(), None),
            Kind::Double => ("double".to_string(), None),
            Kind::String => ("string".to_string(), Some("\"\"")),
            Kind::Object(fields) => (self.declare(prop, fields.clone()), Some("new()")),
            Kind::Array(item) => {
                let (inner, _) = match item.as_ref() {
                    Kind::Unknown => ("object".to_string(), None),
                    Kind::Object(fields) => (self.declare(&singular(prop), fields.clone()), None),
                    Kind::Array(_) => self.type_of(item, &singular(prop)),
                    Kind::Nullable(inner) if matches!(inner.as_ref(), Kind::Object(_)) => {
                        let Kind::Object(fields) = inner.as_ref() else {
                            unreachable!()
                        };
                        (
                            format!("{}?", self.declare(&singular(prop), fields.clone())),
                            None,
                        )
                    }
                    other => self.type_of(other, &singular(prop)),
                };
                (format!("{inner}[]"), Some("[]"))
            }
            Kind::Nullable(inner) => {
                let (ty, _) = self.type_of(inner, prop);
                (format!("{ty}?"), None)
            }
        }
    }
}

/// A JSON key as a C# name in PascalCase: its words (split at `_`, `-`,
/// spaces, other signs and a lower-to-upper turn) each with a capital.
pub fn pascal(key: &str) -> String {
    let mut out = String::new();
    let mut upper_next = true;
    let mut prev_lower = false;
    for c in key.chars() {
        if c.is_alphanumeric() {
            if upper_next || (prev_lower && c.is_uppercase()) {
                out.extend(c.to_uppercase());
            } else {
                out.push(c);
            }
            upper_next = false;
            prev_lower = c.is_lowercase() || c.is_ascii_digit();
        } else {
            upper_next = true;
            prev_lower = false;
        }
    }
    if out.is_empty() {
        return "Value".to_string();
    }
    if out.starts_with(|c: char| c.is_ascii_digit()) {
        out.insert(0, '_');
    }
    out
}

/// A plural property's item: `Items` as `Item`, `Categories` as
/// `Category`, `Boxes` as `Box`; a name that is no plural gets `Item`
/// after it (`DataItem`).
fn singular(name: &str) -> String {
    if let Some(stem) = name.strip_suffix("ies").filter(|s| !s.is_empty()) {
        return format!("{stem}y");
    }
    for ending in ["sses", "xes", "ches", "shes"] {
        if let Some(stem) = name.strip_suffix(ending).filter(|s| !s.is_empty()) {
            return format!("{stem}{}", &ending[..ending.len() - 2]);
        }
    }
    match name.strip_suffix('s') {
        Some(stem) if !stem.is_empty() && !stem.ends_with('s') => stem.to_string(),
        _ => format!("{name}Item"),
    }
}

/// A string as a C# literal.
fn literal(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c.is_control() => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// A class's text, and whether a property kept its key by an attribute.
fn class_text(ty: &Type, indent: &str) -> (String, bool) {
    let mut out = format!("public class {}\n{{\n", ty.name);
    let mut renamed = false;
    for (i, prop) in ty.props.iter().enumerate() {
        if i > 0 {
            out.push('\n');
        }
        if prop.name != prop.key {
            renamed = true;
            out.push_str(&format!(
                "{indent}[JsonPropertyName({})]\n",
                literal(&prop.key)
            ));
        }
        out.push_str(&format!(
            "{indent}public {} {} {{ get; set; }}",
            prop.ty, prop.name
        ));
        if let Some(init) = prop.init {
            out.push_str(&format!(" = {init};"));
        }
        out.push('\n');
    }
    out.push_str("}\n");
    (out, renamed)
}

/// A positional record's text, and whether a property kept its key by an
/// attribute. Its parameters one a line.
fn record_text(ty: &Type, indent: &str) -> (String, bool) {
    if ty.props.is_empty() {
        return (format!("public record {}();\n", ty.name), false);
    }
    let mut out = format!("public record {}(\n", ty.name);
    let mut renamed = false;
    let last = ty.props.len() - 1;
    for (i, prop) in ty.props.iter().enumerate() {
        out.push_str(indent);
        if prop.name != prop.key {
            renamed = true;
            out.push_str(&format!(
                "[property: JsonPropertyName({})] ",
                literal(&prop.key)
            ));
        }
        out.push_str(&format!("{} {}", prop.ty, prop.name));
        out.push_str(if i == last { ");\n" } else { ",\n" });
    }
    (out, renamed)
}

/// Where a C# file's text gets `using <namespace>;` and what is put
/// there: after the last `using` directive of the file's head (its first
/// lines of directives, comments, blank lines and `#` lines), else before
/// its first line of code with a blank line after it. `None` where the file
/// has it already. The offset is in chars.
pub fn using_place(text: &str, namespace: &str) -> Option<(usize, String)> {
    let directive = format!("using {namespace};");
    let mut offset = 0;
    let mut after_last: Option<usize> = None;
    let mut first_code: Option<usize> = None;
    let mut in_comment = false;
    for line in text.split_inclusive('\n') {
        let code = line.trim();
        let len = line.chars().count();
        if in_comment || code.starts_with("/*") {
            in_comment = !code.contains("*/");
        } else if code == directive || code == format!("global {directive}") {
            return None;
        } else if is_using(code) {
            after_last = Some(offset + len);
        } else if !(code.is_empty()
            || code.starts_with("//")
            || code.starts_with('#')
            || code.starts_with("extern alias"))
        {
            first_code = Some(offset);
            break;
        }
        offset += len;
    }
    match after_last {
        Some(at) => {
            // A last line with no line end gets one first.
            let ends = text.chars().nth(at.saturating_sub(1)) == Some('\n');
            let lead = if ends { "" } else { "\n" };
            Some((at, format!("{lead}{directive}\n")))
        }
        None => Some((first_code.unwrap_or(offset), format!("{directive}\n\n"))),
    }
}

/// A `using` directive (`using X;`, `using A = X;`, `global using ...`), not
/// a `using` statement (`using (...)`, `using var`).
fn is_using(code: &str) -> bool {
    let code = code.strip_prefix("global ").unwrap_or(code);
    let Some(rest) = code.strip_prefix("using ") else {
        return false;
    };
    let rest = rest.trim_start();
    code.ends_with(';') && !rest.starts_with('(') && !rest.starts_with("var ")
}

/// `code` pasted at a caret whose line starts with `indent`: every line
/// after the first indented as the caret's line is (blank lines left
/// empty).
pub fn indented(code: &str, indent: &str) -> String {
    let mut out = String::with_capacity(code.len());
    for (i, line) in code.split_inclusive('\n').enumerate() {
        if i > 0 && !line.trim().is_empty() {
            out.push_str(indent);
        }
        out.push_str(line);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"{
        "id": 7,
        "name": "Ada",
        "first_name": "Ada",
        "big": 3000000000,
        "ratio": 0.5,
        "active": true,
        "nickname": null,
        "address": { "street": "Main", "zip": "123" },
        "items": [
            { "sku": "a", "qty": 1 },
            { "sku": "b", "qty": 2.5, "note": "x" }
        ],
        "tags": ["x", "y"],
        "scores": [1, 2],
        "empty": [],
        "matrix": [[1, 2], [3]]
    }"#;

    #[test]
    fn classes_of_an_object() {
        let g = to_csharp(SAMPLE, Shape::Classes, "    ").unwrap();
        assert_eq!(g.usings, [SERIALIZATION]);
        let expected = r#"public class Root
{
    [JsonPropertyName("id")]
    public int Id { get; set; }

    [JsonPropertyName("name")]
    public string Name { get; set; } = "";

    [JsonPropertyName("first_name")]
    public string FirstName { get; set; } = "";

    [JsonPropertyName("big")]
    public long Big { get; set; }

    [JsonPropertyName("ratio")]
    public double Ratio { get; set; }

    [JsonPropertyName("active")]
    public bool Active { get; set; }

    [JsonPropertyName("nickname")]
    public object? Nickname { get; set; }

    [JsonPropertyName("address")]
    public Address Address { get; set; } = new();

    [JsonPropertyName("items")]
    public Item[] Items { get; set; } = [];

    [JsonPropertyName("tags")]
    public string[] Tags { get; set; } = [];

    [JsonPropertyName("scores")]
    public int[] Scores { get; set; } = [];

    [JsonPropertyName("empty")]
    public object[] Empty { get; set; } = [];

    [JsonPropertyName("matrix")]
    public int[][] Matrix { get; set; } = [];
}

public class Address
{
    [JsonPropertyName("street")]
    public string Street { get; set; } = "";

    [JsonPropertyName("zip")]
    public string Zip { get; set; } = "";
}

public class Item
{
    [JsonPropertyName("sku")]
    public string Sku { get; set; } = "";

    [JsonPropertyName("qty")]
    public double Qty { get; set; }

    [JsonPropertyName("note")]
    public string? Note { get; set; }
}
"#;
        assert_eq!(g.code, expected);
    }

    #[test]
    fn records_of_an_array_of_objects() {
        let text = r#"[{"Name": "a", "Size": 1}, {"Name": null, "Size": 2}]"#;
        let g = to_csharp(text, Shape::Records, "\t").unwrap();
        assert!(g.usings.is_empty(), "the keys are the names");
        assert_eq!(
            g.code,
            "public record Root(\n\tstring? Name,\n\tint Size);\n"
        );
        let g = to_csharp(r#"{"user-id": 1, "child": {}}"#, Shape::Records, "  ").unwrap();
        assert_eq!(
            g.code,
            "public record Root(\n  [property: JsonPropertyName(\"user-id\")] int UserId,\n  \
             [property: JsonPropertyName(\"child\")] Child Child);\n\npublic record Child();\n"
        );
    }

    #[test]
    fn names_as_csharp_writes_them() {
        assert_eq!(pascal("first_name"), "FirstName");
        assert_eq!(pascal("first-name"), "FirstName");
        assert_eq!(pascal("firstName"), "FirstName");
        assert_eq!(pascal("URL"), "URL");
        assert_eq!(pascal("2fa"), "_2fa");
        assert_eq!(pascal("a b.c"), "ABC");
        assert_eq!(pascal("$"), "Value");
        assert_eq!(pascal("über"), "Über");
        // A property's name, already a C# name.
        assert_eq!(singular("Items"), "Item");
        assert_eq!(singular("Categories"), "Category");
        assert_eq!(singular("Boxes"), "Box");
        assert_eq!(singular("Addresses"), "Address");
        assert_eq!(singular("Data"), "DataItem");
        // A property named as its type; two keys one name; a type name
        // taken twice.
        let g = to_csharp(
            r#"{"root": 1, "a_b": 1, "aB": 2, "x": {"v": 1}, "y": {"x": {"w": 2}}}"#,
            Shape::Records,
            " ",
        )
        .unwrap();
        assert!(g.code.contains("int RootValue"), "{}", g.code);
        assert!(
            g.code.contains("int AB,") && g.code.contains("int AB2,"),
            "{}",
            g.code
        );
        assert!(g.code.contains("public record X(") && g.code.contains("public record X2("));
        // A key with a quote in it.
        let g = to_csharp(r#"{"a\"b": 1}"#, Shape::Classes, " ").unwrap();
        assert!(
            g.code.contains(r#"[JsonPropertyName("a\"b")]"#),
            "{}",
            g.code
        );
    }

    #[test]
    fn the_using_goes_with_the_files_usings() {
        let ns = SERIALIZATION;
        let line = format!("using {ns};\n");
        // After the last directive of the head.
        let text = "// header\nusing System;\nusing IO = System.IO;\n\nnamespace Demo;\n";
        let (at, put) = using_place(text, ns).unwrap();
        assert_eq!(put, line);
        assert_eq!(
            &text[..at],
            "// header\nusing System;\nusing IO = System.IO;\n"
        );
        // None: before the first code, a blank line after it.
        let text = "/* licence\n   text */\n\nnamespace Demo;\n";
        let (at, put) = using_place(text, ns).unwrap();
        assert_eq!(&text[..at], "/* licence\n   text */\n\n");
        assert_eq!(put, format!("using {ns};\n\n"));
        // There already; a using statement is no directive.
        assert_eq!(using_place(&format!("using System;\n{line}"), ns), None);
        let text = "class A { void M() { using (var x = y) {} } }\n";
        assert_eq!(using_place(text, ns).unwrap().0, 0);
        // A file of directives alone, the last with no line end.
        let (at, put) = using_place("using System;", ns).unwrap();
        assert_eq!((at, put), (13, format!("\nusing {ns};\n")));
        assert_eq!(
            using_place("", ns).unwrap(),
            (0, format!("using {ns};\n\n"))
        );
        // Chars, not bytes.
        let text = "// ü\nusing System;\nclass A {}\n";
        assert_eq!(using_place(text, ns).unwrap().0, 19);
    }

    #[test]
    fn pasted_lines_take_the_carets_indent() {
        assert_eq!(
            indented("public class A\n{\n\n    int X;\n}\n", "    "),
            "public class A\n    {\n\n        int X;\n    }\n"
        );
    }

    #[test]
    fn what_makes_no_type() {
        assert!(to_csharp("12", Shape::Classes, " ").is_err());
        assert!(to_csharp("[1, 2]", Shape::Classes, " ").is_err());
        assert!(to_csharp("not json", Shape::Classes, " ")
            .unwrap_err()
            .starts_with("The clipboard holds no JSON"));
        // Mixed kinds in an array.
        let g = to_csharp(r#"{"m": [1, "a"]}"#, Shape::Records, " ").unwrap();
        assert!(g.code.contains("object[] M"), "{}", g.code);
    }
}
