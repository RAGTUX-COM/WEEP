//! What a pack shows (`weep:pack@0.2.0`, `docs/plugins.md` step 5), as
//! the host hands it to the app: a tool's model, status items, a settings
//! page, code vision entries, a Goto group. Everything a guest hands back
//! is checked and bounded here, so the app draws only what fits its
//! pieces: texts are cut, an action must be one of the pack's own, a
//! location must lie under the workspace's roots, lists are capped.

use crate::bindings::exports::weep::pack0_2_0::{code_vision, goto, status, tool};
use crate::bindings::weep::pack0_2_0::types as types2;
use serde_json::Value;
use std::path::{Path, PathBuf};

pub use crate::bindings::weep::pack0_2_0::shown::Surface;
pub use tool::{Icon as ToolIcon, Kind as RowKind};

/// How many tools a pack may have.
pub const MAX_TOOLS: usize = 4;
/// A tool's rows.
pub const MAX_ROWS: usize = 10_000;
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
const MAX_KEY: usize = 256;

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

/// What a tool shows.
#[derive(Clone, Debug, PartialEq)]
pub struct ToolModel {
    pub rows: Vec<ToolRow>,
    pub empty: Empty,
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
        match &self.kind {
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
        }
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

/// A pack's settings page from its JSON schema's subset (`settings-page`
/// in the world): an object of `properties`, each a boolean, a string (an
/// `enum` of strings makes it a choice), a number or an integer (with
/// `minimum` and `maximum`), each with a `title`, a `description` and a
/// `default` it accepts. A key the subset does not know refuses the page,
/// as a manifest's does: a pack never gets less than it thinks it asked for.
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
        for k in p.keys() {
            if !matches!(
                k.as_str(),
                "type" | "title" | "description" | "default" | "enum" | "minimum" | "maximum"
            ) {
                return Err(at(&format!("the key {k:?} is not read")));
            }
        }
        let text_of = |k: &str| -> Result<Option<String>, String> {
            match p.get(k) {
                None => Ok(None),
                Some(Value::String(s)) => Ok(Some(s.clone())),
                Some(_) => Err(at(&format!("its {k} is not a string"))),
            }
        };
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

/// The values a pack reads through `settings.get`: for each key of its
/// page, the first of `layers` (the workspace's, then the user's) that
/// sets `<pack-id>.<key>` to a value the setting accepts, else its
/// default. A value of the wrong type is passed over, as weep-settings
/// passes over one.
pub fn values(
    id: &str,
    page: &[Setting],
    layers: &[&dyn Fn(&str) -> Option<Value>],
) -> Vec<(String, Value)> {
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

/// What checks a guest's answer: the pack's id, its actions, the roots.
pub(crate) struct Checks<'a> {
    pub pack: &'a str,
    /// The pack's actions, by their id in the pack.
    pub actions: &'a [String],
    pub roots: &'a [PathBuf],
}

impl Checks<'_> {
    /// `<pack>:<action>` for one of the pack's actions; another is dropped.
    fn action(&self, id: Option<String>) -> Option<String> {
        let id = id?;
        self.actions
            .iter()
            .any(|a| *a == id)
            .then(|| format!("{}:{id}", self.pack))
    }

    /// A location under the roots (resolved, so it exists), else none.
    fn location(&self, l: Option<types2::Location>) -> Option<Location> {
        let l = l?;
        let path = crate::confine(&l.path, self.roots).ok()?;
        Some(Location {
            path,
            line: l.line.max(1),
            column: l.column.max(1),
        })
    }

    pub fn tools(&self, listed: Vec<tool::Info>) -> Result<Vec<ToolInfo>, String> {
        if listed.len() > MAX_TOOLS {
            return Err(format!("the pack lists more than {MAX_TOOLS} tools"));
        }
        let mut out: Vec<ToolInfo> = Vec::new();
        for t in listed {
            if !crate::valid_id(&t.id)
                || t.title.trim().is_empty()
                || out.iter().any(|o| o.id == t.id)
            {
                return Err(format!(
                    "the pack's tool {:?} is invalid or listed twice",
                    t.id
                ));
            }
            out.push(ToolInfo {
                id: t.id,
                title: cut(&t.title, MAX_TITLE),
                icon: t.icon,
            });
        }
        Ok(out)
    }

    pub fn model(&self, model: tool::ToolModel) -> Result<ToolModel, String> {
        if model.rows.len() > MAX_ROWS {
            return Err(format!("the tool has more than {MAX_ROWS} rows"));
        }
        let mut parents = Vec::with_capacity(model.rows.len());
        let mut nodes = Vec::with_capacity(model.rows.len());
        for (ix, row) in model.rows.into_iter().enumerate() {
            if row.parent.is_some_and(|p| p as usize >= ix) {
                return Err(format!("the tool's row {ix} comes before its parent"));
            }
            parents.push(row.parent.map(|p| p as usize));
            nodes.push(Some(ToolRow {
                key: cut(&row.key, MAX_KEY),
                text: cut(&row.text, MAX_TEXT),
                secondary: row.secondary.map(|s| cut(&s, MAX_TEXT)),
                kind: row.kind,
                location: self.location(row.location),
                action: self.action(row.action),
                children: Vec::new(),
            }));
        }
        let mut top = Vec::new();
        for ix in (0..nodes.len()).rev() {
            let node = nodes[ix].take().expect("each row is taken once");
            match parents[ix] {
                Some(p) => nodes[p]
                    .as_mut()
                    .expect("a parent comes before")
                    .children
                    .insert(0, node),
                None => top.insert(0, node),
            }
        }
        let e = model.empty;
        Ok(ToolModel {
            rows: top,
            empty: Empty {
                title: cut(&e.title, MAX_TITLE),
                text: cut(&e.text, MAX_TEXT),
                button: e
                    .button
                    .and_then(|b| Some((cut(&b.label, MAX_TITLE), self.action(Some(b.action))?))),
            },
        })
    }

    pub fn status(&self, items: Vec<status::Item>) -> Vec<StatusItem> {
        items
            .into_iter()
            .filter(|i| !i.text.trim().is_empty())
            .take(MAX_STATUS)
            .map(|i| StatusItem {
                key: cut(&i.key, MAX_KEY),
                text: cut(&i.text, MAX_STATUS_TEXT),
                tooltip: i.tooltip.map(|t| cut(&t, MAX_TEXT)),
                action: self.action(i.action),
            })
            .collect()
    }

    pub fn vision(&self, entries: Vec<code_vision::Entry>) -> Vec<VisionEntry> {
        entries
            .into_iter()
            .filter(|e| e.line >= 1 && !e.label.trim().is_empty())
            .take(MAX_VISION)
            .map(|e| VisionEntry {
                key: cut(&e.key, MAX_KEY),
                line: e.line,
                label: cut(&e.label, MAX_TITLE),
                action: self.action(e.action),
            })
            .collect()
    }

    pub fn goto(&self, group: goto::ItemGroup) -> GotoGroup {
        GotoGroup {
            title: cut(&group.title, MAX_TITLE),
            items: group
                .items
                .into_iter()
                .filter(|i| !i.text.trim().is_empty())
                .take(MAX_GOTO)
                .map(|i| GotoItem {
                    key: cut(&i.key, MAX_KEY),
                    text: cut(&i.text, MAX_TEXT),
                    secondary: i.secondary.map(|s| cut(&s, MAX_TEXT)),
                    location: self.location(i.location),
                    action: self.action(i.action),
                })
                // An item that neither opens nor runs anything is no row.
                .filter(|i| i.location.is_some() || i.action.is_some())
                .collect(),
        }
    }
}

/// A path for a [`Location`] as the app shows it: relative to `root`.
pub fn shown_path(path: &Path, root: &Path) -> String {
    path.strip_prefix(root)
        .unwrap_or(path)
        .to_string_lossy()
        .into_owned()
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

    #[test]
    fn answers_are_checked() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("a.txt"), "x").unwrap();
        let roots = vec![dir.path().to_path_buf()];
        let actions = vec!["go".to_string()];
        let c = Checks {
            pack: "p",
            actions: &actions,
            roots: &roots,
        };
        let row = |parent, key: &str, action: Option<&str>, path: Option<&str>| tool::Row {
            parent,
            key: key.into(),
            text: format!("{key}\nmore"),
            secondary: None,
            kind: RowKind::Plain,
            location: path.map(|p| types2::Location {
                path: p.into(),
                line: 0,
                column: 2,
            }),
            action: action.map(Into::into),
        };
        let m = c
            .model(tool::ToolModel {
                rows: vec![
                    row(None, "a", Some("go"), Some("a.txt")),
                    row(Some(0), "a/1", Some("other"), Some("../../etc/passwd")),
                    row(None, "b", None, Some("missing.txt")),
                ],
                empty: tool::Empty {
                    title: "Nothing".into(),
                    text: "Here".into(),
                    button: Some(tool::Button {
                        label: "Go".into(),
                        action: "go".into(),
                    }),
                },
            })
            .unwrap();
        assert_eq!(m.rows.len(), 2);
        assert_eq!(m.rows[0].text, "a more");
        assert_eq!(m.rows[0].action.as_deref(), Some("p:go"));
        let at = m.rows[0].location.as_ref().unwrap();
        assert_eq!((at.line, at.column), (1, 2));
        assert_eq!(m.rows[0].children[0].action, None, "not the pack's");
        assert_eq!(m.rows[0].children[0].location, None, "outside the roots");
        assert_eq!(m.rows[1].location, None, "not there");
        assert_eq!(m.empty.button, Some(("Go".into(), "p:go".into())));
        assert!(c
            .model(tool::ToolModel {
                rows: vec![row(Some(0), "self", None, None)],
                empty: m_empty(),
            })
            .is_err());
        let items = c.status(
            (0..5)
                .map(|i| status::Item {
                    key: i.to_string(),
                    text: "x".repeat(100),
                    tooltip: None,
                    action: Some("go".into()),
                })
                .collect(),
        );
        assert_eq!(items.len(), MAX_STATUS);
        assert_eq!(items[0].text.chars().count(), MAX_STATUS_TEXT);
        let g = c.goto(goto::ItemGroup {
            title: "G".into(),
            items: vec![
                goto::Item {
                    key: "k".into(),
                    text: "opens".into(),
                    secondary: None,
                    location: Some(types2::Location {
                        path: "a.txt".into(),
                        line: 3,
                        column: 1,
                    }),
                    action: None,
                },
                goto::Item {
                    key: "n".into(),
                    text: "does nothing".into(),
                    secondary: None,
                    location: None,
                    action: Some("nope".into()),
                },
            ],
        });
        assert_eq!(g.items.len(), 1);
        let v = c.vision(vec![
            code_vision::Entry {
                key: "k".into(),
                line: 0,
                label: "x".into(),
                action: None,
            },
            code_vision::Entry {
                key: "k".into(),
                line: 2,
                label: "2 refs".into(),
                action: Some("go".into()),
            },
        ]);
        assert_eq!(v.len(), 1);
        assert_eq!(v[0].action.as_deref(), Some("p:go"));
        assert!(c
            .tools(vec![
                tool::Info {
                    id: "t".into(),
                    title: "T".into(),
                    icon: ToolIcon::Rows
                };
                2
            ])
            .is_err());
    }

    fn m_empty() -> tool::Empty {
        tool::Empty {
            title: String::new(),
            text: String::new(),
            button: None,
        }
    }
}
