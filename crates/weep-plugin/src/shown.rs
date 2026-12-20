//! A guest's answers about what it shows (`weep:pack@0.2.0`), checked
//! and bounded into `weep_pack::shown`'s plain data, so the app draws only
//! what fits its pieces: texts are cut, an action must be one of the
//! pack's own, a location must lie under the workspace's roots, lists are
//! capped.

use crate::bindings::exports::weep::pack0_2_0::{code_vision, goto, status, tool};
use crate::bindings::weep::pack0_2_0::shown as wit_shown;
use crate::bindings::weep::pack0_2_0::types as types2;
use std::path::PathBuf;
pub use weep_pack::shown::*;

impl From<wit_shown::Surface> for Surface {
    fn from(s: wit_shown::Surface) -> Surface {
        match s {
            wit_shown::Surface::Tool => Surface::Tool,
            wit_shown::Surface::Status => Surface::Status,
            wit_shown::Surface::CodeVision => Surface::CodeVision,
        }
    }
}

fn icon(i: tool::Icon) -> ToolIcon {
    use tool::Icon as W;
    match i {
        W::Rows => ToolIcon::Rows,
        W::Tree => ToolIcon::Tree,
        W::Build => ToolIcon::Build,
        W::Run => ToolIcon::Run,
        W::Debug => ToolIcon::Debug,
        W::Tests => ToolIcon::Tests,
        W::Problems => ToolIcon::Problems,
        W::Todo => ToolIcon::Todo,
        W::Search => ToolIcon::Search,
        W::Folder => ToolIcon::Folder,
        W::Database => ToolIcon::Database,
        W::Terminal => ToolIcon::Terminal,
        W::History => ToolIcon::History,
        W::Bookmark => ToolIcon::Bookmark,
        W::Hierarchy => ToolIcon::Hierarchy,
        W::Console => ToolIcon::Console,
        W::Coverage => ToolIcon::Coverage,
        W::Vcs => ToolIcon::Vcs,
    }
}

fn kind(k: tool::Kind) -> RowKind {
    use tool::Kind as W;
    match k {
        W::Plain => RowKind::Plain,
        W::Error => RowKind::Error,
        W::Warning => RowKind::Warning,
        W::Info => RowKind::Info,
        W::Passed => RowKind::Passed,
        W::Failed => RowKind::Failed,
        W::Ignored => RowKind::Ignored,
        W::Running => RowKind::Running,
        W::File => RowKind::File,
        W::Folder => RowKind::Folder,
    }
}

fn button_icon(i: tool::ButtonIcon) -> ButtonIcon {
    use tool::ButtonIcon as W;
    match i {
        W::Refresh => ButtonIcon::Refresh,
        W::Run => ButtonIcon::Run,
        W::Rerun => ButtonIcon::Rerun,
        W::Stop => ButtonIcon::Stop,
        W::Debug => ButtonIcon::Debug,
        W::Filter => ButtonIcon::Filter,
        W::Add => ButtonIcon::Add,
        W::Delete => ButtonIcon::Delete,
        W::Settings => ButtonIcon::Settings,
        W::Previous => ButtonIcon::Previous,
        W::Next => ButtonIcon::Next,
    }
}

fn mark_kind(k: code_vision::MarkKind) -> MarkKind {
    use code_vision::MarkKind as W;
    match k {
        W::Implemented => MarkKind::Implemented,
        W::Implementing => MarkKind::Implementing,
        W::Recursive => MarkKind::Recursive,
    }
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
            .contains(&id)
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

    pub(crate) fn tools(&self, listed: Vec<tool::Info>) -> Result<Vec<ToolInfo>, String> {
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
                icon: icon(t.icon),
            });
        }
        Ok(out)
    }

    pub(crate) fn model(&self, model: tool::ToolModel) -> Result<ToolModel, String> {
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
                kind: kind(row.kind),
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
        // A button that runs nothing of the pack's is dropped, as a row's
        // action is.
        let buttons = model
            .buttons
            .into_iter()
            .filter_map(|b| {
                Some(ToolButton {
                    icon: button_icon(b.icon),
                    tooltip: cut(&b.tooltip, MAX_TITLE),
                    action: self.action(Some(b.action))?,
                    enabled: b.enabled,
                })
            })
            .take(MAX_BUTTONS)
            .collect();
        Ok(ToolModel {
            rows: top,
            buttons,
            empty: Empty {
                title: cut(&e.title, MAX_TITLE),
                text: cut(&e.text, MAX_TEXT),
                button: e
                    .button
                    .and_then(|b| Some((cut(&b.label, MAX_TITLE), self.action(Some(b.action))?))),
            },
        })
    }

    pub(crate) fn status(&self, items: Vec<status::Item>) -> Vec<StatusItem> {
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

    pub(crate) fn vision(&self, entries: Vec<code_vision::Entry>) -> Vec<VisionEntry> {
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

    pub(crate) fn marks(&self, marks: Vec<code_vision::Mark>) -> Vec<Mark> {
        marks
            .into_iter()
            .filter(|m| m.line >= 1)
            .take(MAX_MARKS)
            .map(|m| Mark {
                key: cut(&m.key, MAX_KEY),
                line: m.line,
                kind: mark_kind(m.kind),
                tooltip: cut(&m.tooltip, MAX_TEXT),
                action: self.action(m.action),
            })
            .collect()
    }

    pub(crate) fn goto(&self, group: goto::ItemGroup) -> GotoGroup {
        GotoGroup {
            before_query: group.before_query,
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

#[cfg(test)]
mod tests {
    use super::*;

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
            kind: tool::Kind::Plain,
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
                buttons: [("go", true), ("other", true), ("go", false)]
                    .into_iter()
                    .map(|(action, enabled)| tool::ToolbarButton {
                        icon: tool::ButtonIcon::Refresh,
                        tooltip: "Refresh\nnow".into(),
                        action: action.into(),
                        enabled,
                    })
                    .collect(),
            })
            .unwrap();
        let tips: Vec<(&str, &str, bool)> = m
            .buttons
            .iter()
            .map(|b| (b.tooltip.as_str(), b.action.as_str(), b.enabled))
            .collect();
        assert_eq!(
            tips,
            [
                ("Refresh now", "p:go", true),
                ("Refresh now", "p:go", false)
            ],
            "a button of another's action is dropped"
        );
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
                buttons: Vec::new(),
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
            before_query: true,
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
        assert!(g.before_query);
        let marks = c.marks(vec![
            code_vision::Mark {
                key: "m".into(),
                line: 0,
                kind: code_vision::MarkKind::Recursive,
                tooltip: "no line".into(),
                action: None,
            },
            code_vision::Mark {
                key: "m".into(),
                line: 4,
                kind: code_vision::MarkKind::Implemented,
                tooltip: "Implemented in\n2 places".into(),
                action: Some("go".into()),
            },
            code_vision::Mark {
                key: "x".into(),
                line: 5,
                kind: code_vision::MarkKind::Implementing,
                tooltip: String::new(),
                action: Some("not-ours".into()),
            },
        ]);
        assert_eq!(marks.len(), 2, "a mark on no line is dropped");
        assert_eq!(marks[0].kind, MarkKind::Implemented);
        assert_eq!(marks[0].tooltip, "Implemented in 2 places");
        assert_eq!(marks[0].action.as_deref(), Some("p:go"));
        assert_eq!(marks[1].action, None, "not the pack's");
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
                    icon: tool::Icon::Rows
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
