//! What a pack shows (`weep:pack@0.2.0`, `docs/plugins.md` step 5), as
//! plain data: a tool's model and its toolbar's buttons, status items, a
//! settings page read from a JSON schema's subset, code vision entries and
//! gutter marks, a Goto group, and the bounds
//! the host holds a pack's answers to (`weep-plugin`'s `shown` checks
//! them). Here so the app draws them with or without the host.

use serde_json::Value;
use std::path::PathBuf;

/// A tool's tab icon, one of WEEP's (`tool.icon` in the world).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ToolIcon {
    Rows,
    Tree,
    Build,
    Run,
    Debug,
    Tests,
    Problems,
    Todo,
    Search,
    Folder,
    Database,
    Terminal,
    History,
    Bookmark,
    Hierarchy,
    Console,
    Coverage,
    Vcs,
}

/// A row's icon, one of WEEP's (`tool.kind` in the world).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RowKind {
    Plain,
    Error,
    Warning,
    Info,
    Passed,
    Failed,
    Ignored,
    Running,
    File,
    Folder,
}

/// A toolbar button's icon, one of WEEP's (`tool.button-icon` in the world).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ButtonIcon {
    Refresh,
    Run,
    Rerun,
    Stop,
    Debug,
    Filter,
    Add,
    Delete,
    Settings,
    Previous,
    Next,
}

/// A gutter mark's icon, one of WEEP's marks (`code-vision.mark-kind`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MarkKind {
    Implemented,
    Implementing,
    Recursive,
}

/// What a pack's action says changed (`shown.changed`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Surface {
    Tool,
    Status,
    CodeVision,
}

/// How many tools a pack may have.
pub const MAX_TOOLS: usize = 4;
/// A tool's rows.
pub const MAX_ROWS: usize = 10_000;
/// A tool's toolbar buttons.
pub const MAX_BUTTONS: usize = 6;
/// Gutter marks of one file.
pub const MAX_MARKS: usize = 200;
/// A Goto group's items shown before a query is typed.
pub const GOTO_BEFORE_QUERY: usize = 5;
/// Status items of one pack.
pub const MAX_STATUS: usize = 3;
/// A status item's text, in chars.
pub const MAX_STATUS_TEXT: usize = 64;
/// Code vision entries of one file.
pub const MAX_VISION: usize = 200;
/// Items of a Goto group.
pub const MAX_GOTO: usize = 1000;
/// A title's chars (a tool's, a group's, an empty state's, a button's).
pub const MAX_TITLE: usize = 64;
/// Any other text's chars.
pub const MAX_TEXT: usize = 512;
/// Settings on a page.
pub const MAX_SETTINGS: usize = 100;
/// A key's chars.
pub const MAX_KEY: usize = 256;

/// `text` cut to `max` chars, its newlines made spaces.
pub fn cut(text: &str, max: usize) -> String {
    let one: String = text
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    match one.char_indices().nth(max) {
        Some((at, _)) => {
            let mut s = one[..at].to_string();
            s.pop();
            s.push('…');
            s
        }
        None => one,
    }
}

/// A place in a file under the workspace's roots.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Location {
    pub path: PathBuf,
    /// From 1.
    pub line: u32,
    /// From 1.
    pub column: u32,
}

/// A tool as the chooser lists it.
#[derive(Clone, Debug, PartialEq)]
pub struct ToolInfo {
    pub id: String,
    pub title: String,
    pub icon: ToolIcon,
}

/// A row of a tool's tree.
#[derive(Clone, Debug, PartialEq)]
pub struct ToolRow {
    pub key: String,
    pub text: String,
    pub secondary: Option<String>,
    pub kind: RowKind,
    pub location: Option<Location>,
    /// `<pack>:<action>`.
    pub action: Option<String>,
    pub children: Vec<ToolRow>,
}

/// Fleet's empty tool, as a pack words it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Empty {
    pub title: String,
    pub text: String,
    /// The button's label and its action, `<pack>:<action>`.
    pub button: Option<(String, String)>,
}

/// A button on a tool's toolbar.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ToolButton {
    pub icon: ButtonIcon,
    pub tooltip: String,
    /// `<pack>:<action>`.
    pub action: String,
    pub enabled: bool,
}

/// What a tool shows.
#[derive(Clone, Debug, PartialEq)]
pub struct ToolModel {
    pub rows: Vec<ToolRow>,
    pub empty: Empty,
    /// The toolbar's buttons, left to right; none: no toolbar.
    pub buttons: Vec<ToolButton>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StatusItem {
    pub key: String,
    pub text: String,
    pub tooltip: Option<String>,
    pub action: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VisionEntry {
    pub key: String,
    /// From 1.
    pub line: u32,
    pub label: String,
    pub action: Option<String>,
}

/// A gutter mark on a line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mark {
    pub key: String,
    /// From 1.
    pub line: u32,
    pub kind: MarkKind,
    pub tooltip: String,
    pub action: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GotoItem {
    pub key: String,
    pub text: String,
    pub secondary: Option<String>,
    pub location: Option<Location>,
    pub action: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GotoGroup {
    pub title: String,
    pub items: Vec<GotoItem>,
    /// Its first [`GOTO_BEFORE_QUERY`] items show before a query is typed.
    pub before_query: bool,
}

/// What a setting holds.
#[derive(Clone, Debug, PartialEq)]
pub enum SettingKind {
    Bool,
    Text,
    /// A string from these.
    Choice(Vec<String>),
    Number {
        integer: bool,
        minimum: Option<f64>,
        maximum: Option<f64>,
    },
    /// A JSON array whose items are each of this simple kind.
    List(Box<SettingKind>),
    /// A JSON object one level deep.
    Map(MapKind),
}

/// What a map setting's keys may be.
#[derive(Clone, Debug, PartialEq)]
pub enum MapKind {
    /// These keys, each of its simple kind; a key left out is allowed.
    Fields(Vec<(String, SettingKind)>),
    /// Any key, every value of this simple kind.
    Any(Box<SettingKind>),
}

impl SettingKind {
    /// Whether it is one of the simple kinds (no list or map).
    pub fn is_simple(&self) -> bool {
        !matches!(self, SettingKind::List(_) | SettingKind::Map(_))
    }

    /// Whether `value` is one of this kind's values.
    pub fn accepts(&self, value: &Value) -> bool {
        match self {
            SettingKind::Bool => value.is_boolean(),
            SettingKind::Text => value.is_string(),
            SettingKind::Choice(choices) => value
                .as_str()
                .is_some_and(|v| choices.iter().any(|c| c == v)),
            SettingKind::Number {
                integer,
                minimum,
                maximum,
            } => {
                let Some(n) = value.as_f64() else {
                    return false;
                };
                (!integer || value.is_i64() || value.is_u64())
                    && minimum.is_none_or(|m| n >= m)
                    && maximum.is_none_or(|m| n <= m)
            }
            SettingKind::List(item) => value
                .as_array()
                .is_some_and(|items| items.iter().all(|v| item.accepts(v))),
            SettingKind::Map(MapKind::Any(kind)) => value
                .as_object()
                .is_some_and(|map| map.values().all(|v| kind.accepts(v))),
            SettingKind::Map(MapKind::Fields(fields)) => value.as_object().is_some_and(|map| {
                map.iter().all(|(k, v)| {
                    fields
                        .iter()
                        .any(|(name, kind)| name == k && kind.accepts(v))
                })
            }),
        }
    }
}

/// One key of a pack's settings page.
#[derive(Clone, Debug, PartialEq)]
pub struct Setting {
    /// After `<pack-id>.`.
    pub key: String,
    pub title: String,
    pub description: Option<String>,
    pub kind: SettingKind,
    pub default: Value,
}

impl Setting {
    /// Whether `value` is one this setting may hold.
    pub fn accepts(&self, value: &Value) -> bool {
        self.kind.accepts(value)
    }
}

/// A settings key's last part: ASCII letters, digits, `-` and `_`, parts
/// joined by `.`.
fn valid_key(key: &str) -> bool {
    !key.is_empty()
        && key.len() <= MAX_KEY
        && key.split('.').all(|part| {
            !part.is_empty()
                && part
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
        })
}

/// A simple kind (a boolean, a string, a choice, a number) from a schema
/// object whose keys are `type`, `enum`, `minimum`, `maximum` and those of
/// `extra`; `at` words an error.
fn simple_kind(
    p: &serde_json::Map<String, Value>,
    extra: &[&str],
    at: &dyn Fn(&str) -> String,
) -> Result<SettingKind, String> {
    for k in p.keys() {
        if !matches!(k.as_str(), "type" | "enum" | "minimum" | "maximum")
            && !extra.contains(&k.as_str())
        {
            return Err(at(&format!("the key {k:?} is not read")));
        }
    }
    let number_of = |k: &str| -> Result<Option<f64>, String> {
        match p.get(k) {
            None => Ok(None),
            Some(v) => v
                .as_f64()
                .map(Some)
                .ok_or_else(|| at(&format!("its {k} is not a number"))),
        }
    };
    let kind = match p.get("type").and_then(Value::as_str) {
        Some("boolean") => SettingKind::Bool,
        Some("string") => match p.get("enum") {
            None => SettingKind::Text,
            Some(Value::Array(items)) if !items.is_empty() => SettingKind::Choice(
                items
                    .iter()
                    .map(|i| {
                        i.as_str()
                            .map(|s| cut(s, MAX_TITLE))
                            .ok_or_else(|| at("an enum item is not a string"))
                    })
                    .collect::<Result<_, _>>()?,
            ),
            Some(_) => return Err(at("its enum is not a list of strings")),
        },
        Some(t @ ("number" | "integer")) => SettingKind::Number {
            integer: t == "integer",
            minimum: number_of("minimum")?,
            maximum: number_of("maximum")?,
        },
        Some(other) => return Err(at(&format!("the type {other:?} is not read"))),
        None => return Err(at("it has no type")),
    };
    if p.contains_key("enum") && !matches!(kind, SettingKind::Choice(_)) {
        return Err(at("only a string has an enum"));
    }
    if (p.contains_key("minimum") || p.contains_key("maximum"))
        && !matches!(kind, SettingKind::Number { .. })
    {
        return Err(at("only a number has a minimum or maximum"));
    }
    Ok(kind)
}

/// How many fields a map setting may name.
const MAX_FIELDS: usize = 100;

/// A property's kind: a simple one, a list of a simple one (`items`), or
/// a map one level deep (`properties` of simple kinds, or one simple
/// `additionalProperties` for any key).
fn property_kind(
    p: &serde_json::Map<String, Value>,
    at: &dyn Fn(&str) -> String,
) -> Result<SettingKind, String> {
    const OWN: [&str; 3] = ["title", "description", "default"];
    let sub = |v: &Value, what: &str| -> Result<SettingKind, String> {
        let inner = v
            .as_object()
            .ok_or_else(|| at(&format!("its {what} is not an object")))?;
        let at_inner = |e: &str| at(&format!("its {what}: {e}"));
        simple_kind(inner, &[], &at_inner)
    };
    match p.get("type").and_then(Value::as_str) {
        Some("array") => {
            for k in p.keys() {
                if !matches!(k.as_str(), "type" | "items") && !OWN.contains(&k.as_str()) {
                    return Err(at(&format!("the key {k:?} is not read")));
                }
            }
            let items = p.get("items").ok_or_else(|| at("a list has no items"))?;
            Ok(SettingKind::List(Box::new(sub(items, "items")?)))
        }
        Some("object") => {
            for k in p.keys() {
                if !matches!(k.as_str(), "type" | "properties" | "additionalProperties")
                    && !OWN.contains(&k.as_str())
                {
                    return Err(at(&format!("the key {k:?} is not read")));
                }
            }
            match (p.get("properties"), p.get("additionalProperties")) {
                (Some(props), None) => {
                    let props = props
                        .as_object()
                        .ok_or_else(|| at("its properties are not an object"))?;
                    if props.is_empty() || props.len() > MAX_FIELDS {
                        return Err(at(&format!(
                            "a map names between 1 and {MAX_FIELDS} properties"
                        )));
                    }
                    let fields = props
                        .iter()
                        .map(|(name, v)| {
                            if !valid_key(name) || name.contains('.') {
                                return Err(at(&format!(
                                    "the property name {name:?} is not letters, digits, `-` and `_`"
                                )));
                            }
                            Ok((name.clone(), sub(v, &format!("property {name:?}"))?))
                        })
                        .collect::<Result<_, _>>()?;
                    Ok(SettingKind::Map(MapKind::Fields(fields)))
                }
                (None, Some(any)) => Ok(SettingKind::Map(MapKind::Any(Box::new(sub(
                    any,
                    "additionalProperties",
                )?)))),
                (Some(_), Some(_)) => {
                    Err(at("a map has properties or additionalProperties, not both"))
                }
                (None, None) => Err(at("a map has no properties or additionalProperties")),
            }
        }
        _ => simple_kind(p, &OWN, at),
    }
}

/// A pack's settings page from its JSON schema's subset (`settings-page`
/// in the world): an object of `properties`, each a boolean, a string (an
/// `enum` of strings makes it a choice), a number or an integer (with
/// `minimum` and `maximum`), a list of one of those (`"type": "array"`,
/// `items`) or a map one level deep (`"type": "object"`, its `properties`
/// each one of those, or `additionalProperties` one of those for any key),
/// each with a `title`, a `description` and a `default` it accepts. A key
/// the subset does not know refuses the page, as a manifest's does: a pack
/// never gets less than it thinks it asked for.
pub fn parse_schema(text: &str) -> Result<Vec<Setting>, String> {
    let root: Value = serde_json::from_str(text).map_err(|e| format!("the schema: {e}"))?;
    let root = root.as_object().ok_or("the schema is not an object")?;
    for key in root.keys() {
        if !matches!(key.as_str(), "type" | "title" | "properties" | "$schema") {
            return Err(format!("the schema's key {key:?} is not read"));
        }
    }
    if root.get("type").is_some_and(|t| t != "object") {
        return Err("the schema's type is not \"object\"".into());
    }
    let properties = root
        .get("properties")
        .and_then(Value::as_object)
        .ok_or("the schema has no properties")?;
    if properties.len() > MAX_SETTINGS {
        return Err(format!(
            "the schema has more than {MAX_SETTINGS} properties"
        ));
    }
    let mut out = Vec::new();
    for (key, p) in properties {
        let at = |what: &str| format!("the property {key:?}: {what}");
        if !valid_key(key) {
            return Err(at("its name is not letters, digits, `-`, `_` and `.`"));
        }
        let p = p.as_object().ok_or_else(|| at("not an object"))?;
        let text_of = |k: &str| -> Result<Option<String>, String> {
            match p.get(k) {
                None => Ok(None),
                Some(Value::String(s)) => Ok(Some(s.clone())),
                Some(_) => Err(at(&format!("its {k} is not a string"))),
            }
        };
        let kind = property_kind(p, &at)?;
        let title = text_of("title")?
            .filter(|t| !t.trim().is_empty())
            .ok_or_else(|| at("it has no title"))?;
        let mut setting = Setting {
            key: key.clone(),
            title: cut(&title, MAX_TITLE),
            description: text_of("description")?.map(|d| cut(&d, MAX_TEXT)),
            default: Value::Null,
            kind,
        };
        let default = p
            .get("default")
            .cloned()
            .ok_or_else(|| at("it has no default"))?;
        if !setting.accepts(&default) {
            return Err(at("its default is not one of its values"));
        }
        setting.default = default;
        out.push(setting);
    }
    Ok(out)
}

/// One settings file's value for a full key.
pub type Layer<'a> = dyn Fn(&str) -> Option<Value> + 'a;

/// The values a pack reads through `settings.get`: for each key of its
/// page, the first of `layers` (the workspace's, then the user's) that
/// sets `<pack-id>.<key>` to a value the setting accepts, else its
/// default. A value of the wrong type is passed over, as weep-settings
/// passes over one.
pub fn values(id: &str, page: &[Setting], layers: &[&Layer]) -> Vec<(String, Value)> {
    page.iter()
        .map(|s| {
            let full = format!("{id}.{}", s.key);
            let value = layers
                .iter()
                .filter_map(|layer| layer(&full))
                .find(|v| s.accepts(v))
                .unwrap_or_else(|| s.default.clone());
            (s.key.clone(), value)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn texts_are_cut_on_one_line() {
        assert_eq!(cut("a\nb", 10), "a b");
        assert_eq!(cut("abcdef", 4), "abc…");
        assert_eq!(cut("abcd", 4), "abcd");
    }

    #[test]
    fn a_schema_becomes_settings() {
        let page = parse_schema(
            r#"{"type": "object", "properties": {
                "greet": {"type": "boolean", "title": "Greet", "default": true},
                "name": {"type": "string", "title": "Name", "description": "Who", "default": ""},
                "mode": {"type": "string", "title": "Mode", "enum": ["fast", "slow"], "default": "fast"},
                "depth": {"type": "integer", "title": "Depth", "minimum": 1, "maximum": 9, "default": 3}
            }}"#,
        )
        .unwrap();
        let keys: Vec<&str> = page.iter().map(|s| s.key.as_str()).collect();
        assert_eq!(
            keys,
            ["greet", "name", "mode", "depth"],
            "the schema's order"
        );
        assert_eq!(page[1].description.as_deref(), Some("Who"));
        assert_eq!(
            page[2].kind,
            SettingKind::Choice(vec!["fast".into(), "slow".into()])
        );
        assert!(page[3].accepts(&json!(9)) && !page[3].accepts(&json!(10)));
        assert!(!page[3].accepts(&json!(2.5)));
        for refused in [
            "[]",
            r#"{"properties": {"a": {"type": "array", "title": "A", "default": []}}}"#,
            r#"{"properties": {"a": {"type": "array", "title": "A", "items": {"type": "array", "items": {"type": "string"}}, "default": []}}}"#,
            r#"{"properties": {"a": {"type": "array", "title": "A", "items": {"type": "string"}, "default": [1]}}}"#,
            r#"{"properties": {"a": {"type": "array", "title": "A", "items": {"type": "string", "title": "x"}, "default": []}}}"#,
            r#"{"properties": {"a": {"type": "object", "title": "A", "default": {}}}}"#,
            r#"{"properties": {"a": {"type": "object", "title": "A", "properties": {"b": {"type": "object", "additionalProperties": {"type": "string"}}}, "default": {}}}}"#,
            r#"{"properties": {"a": {"type": "object", "title": "A", "properties": {"b": {"type": "string"}}, "additionalProperties": {"type": "string"}, "default": {}}}}"#,
            r#"{"properties": {"a": {"type": "object", "title": "A", "properties": {"b": {"type": "string"}}, "default": {"c": "x"}}}}"#,
            r#"{"properties": {"a": {"type": "boolean", "default": true}}}"#,
            r#"{"properties": {"a": {"type": "boolean", "title": "A"}}}"#,
            r#"{"properties": {"a": {"type": "boolean", "title": "A", "default": 1}}}"#,
            r#"{"properties": {"a": {"type": "string", "title": "A", "enum": ["x"], "default": "y"}}}"#,
            r#"{"properties": {"a": {"type": "boolean", "title": "A", "default": true, "pattern": "x"}}}"#,
            r#"{"properties": {"a b": {"type": "boolean", "title": "A", "default": true}}}"#,
            r#"{"properties": {}, "required": []}"#,
            r#"{"properties": {"a": {"type": "boolean", "title": "A", "default": true, "minimum": 1}}}"#,
        ] {
            assert!(parse_schema(refused).is_err(), "{refused}");
        }
    }

    #[test]
    fn lists_and_maps_of_simple_kinds() {
        let page = parse_schema(
            r#"{"properties": {
                "globs": {"type": "array", "title": "Globs", "items": {"type": "string"}, "default": ["*.md"]},
                "sizes": {"type": "array", "title": "Sizes", "items": {"type": "integer", "minimum": 1}, "default": []},
                "modes": {"type": "array", "title": "Modes", "items": {"type": "string", "enum": ["a", "b"]}, "default": ["a"]},
                "env": {"type": "object", "title": "Env", "additionalProperties": {"type": "string"}, "default": {}},
                "limits": {"type": "object", "title": "Limits", "properties": {
                    "lines": {"type": "integer", "minimum": 0}, "strict": {"type": "boolean"}
                }, "default": {"lines": 10}}
            }}"#,
        )
        .unwrap();
        assert_eq!(page.len(), 5);
        assert!(!page[0].kind.is_simple());
        assert!(page[0].accepts(&json!(["a", "b"])) && !page[0].accepts(&json!([1])));
        assert!(page[1].accepts(&json!([1, 2])) && !page[1].accepts(&json!([0])));
        assert!(!page[1].accepts(&json!("1")), "a list, not one");
        assert!(page[2].accepts(&json!(["b"])) && !page[2].accepts(&json!(["c"])));
        assert!(page[3].accepts(&json!({"A": "1"})) && !page[3].accepts(&json!({"A": 1})));
        assert!(page[4].accepts(&json!({"strict": true})));
        assert!(
            !page[4].accepts(&json!({"other": true})),
            "not one of its fields"
        );
        assert!(!page[4].accepts(&json!({"lines": -1})));
    }

    #[test]
    fn values_come_from_the_workspace_over_the_user_else_the_default() {
        let page = parse_schema(
            r#"{"properties": {
                "a": {"type": "boolean", "title": "A", "default": false},
                "b": {"type": "string", "title": "B", "default": "x"},
                "c": {"type": "integer", "title": "C", "default": 1}
            }}"#,
        )
        .unwrap();
        let workspace = |k: &str| (k == "p.a").then(|| json!(true));
        let user = |k: &str| match k {
            "p.a" => Some(json!(false)),
            "p.b" => Some(json!("u")),
            // The wrong type: passed over.
            "p.c" => Some(json!("three")),
            _ => None,
        };
        assert_eq!(
            values("p", &page, &[&workspace, &user]),
            [
                ("a".to_string(), json!(true)),
                ("b".to_string(), json!("u")),
                ("c".to_string(), json!(1)),
            ]
        );
    }
}
