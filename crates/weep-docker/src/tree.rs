//! The Docker tool's rows: five groups, a group only where it holds
//! something, a Compose project's containers under it and nowhere else.
//! Rows are found again by their [`Key`], so a refresh keeps the selection
//! and what is open.

use crate::model::{Container, Snapshot, State};
use std::collections::HashSet;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Group {
    Projects,
    Containers,
    Images,
    Volumes,
    Networks,
}

impl Group {
    pub fn title(self) -> &'static str {
        match self {
            Group::Projects => "Compose Projects",
            Group::Containers => "Containers",
            Group::Images => "Images",
            Group::Volumes => "Volumes",
            Group::Networks => "Networks",
        }
    }

    /// What runs is open at first, what is stored is closed.
    fn open_at_first(self) -> bool {
        matches!(self, Group::Projects | Group::Containers)
    }
}

/// What a row stands for.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Key {
    Group(Group),
    /// A Compose project by its name.
    Project(String),
    /// A container by its id.
    Container(String),
    /// An image by its id and, where it has one, this name of it.
    Image {
        id: String,
        name: Option<String>,
    },
    Volume(String),
    /// A network by its id.
    Network(String),
}

impl Key {
    /// Whether the row is open before anyone touched it.
    fn open_at_first(&self) -> bool {
        match self {
            Key::Group(group) => group.open_at_first(),
            Key::Project(_) => true,
            _ => false,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub key: Key,
    pub depth: usize,
    pub label: String,
    /// The dimmed text after the label.
    pub detail: String,
    /// A container's state.
    pub state: Option<State>,
    /// `Some(open)` for a row that folds.
    pub open: Option<bool>,
}

/// Twelve characters of an id, as the CLI shortens it.
pub fn short(id: &str) -> &str {
    let id = id.strip_prefix("sha256:").unwrap_or(id);
    id.char_indices().nth(12).map_or(id, |(at, _)| &id[..at])
}

fn join(parts: &[&str]) -> String {
    let parts: Vec<&str> = parts.iter().copied().filter(|p| !p.is_empty()).collect();
    parts.join(" · ")
}

fn container_row(container: &Container, depth: usize, label: String) -> Row {
    Row {
        key: Key::Container(container.id.clone()),
        depth,
        label,
        detail: join(&[&container.state.words(), &container.image, &container.ports]),
        state: Some(container.state),
        open: None,
    }
}

/// The rows of `snapshot`; `toggled` holds the rows the user opened or
/// closed. With a `filter` only what holds it (in its label or detail,
/// whatever case) is there, its parents open.
pub fn rows(snapshot: &Snapshot, toggled: &HashSet<Key>, filter: &str) -> Vec<Row> {
    let filter = filter.trim().to_lowercase();
    let keeps = |row: &Row| {
        filter.is_empty()
            || row.label.to_lowercase().contains(&filter)
            || row.detail.to_lowercase().contains(&filter)
    };
    let is_open = |key: &Key| !filter.is_empty() || key.open_at_first() != toggled.contains(key);
    let mut out = Vec::new();
    let mut group = |group: Group, count: usize, children: Vec<Row>| {
        if children.is_empty() {
            return;
        }
        let key = Key::Group(group);
        let open = is_open(&key);
        out.push(Row {
            key,
            depth: 0,
            label: group.title().into(),
            detail: count.to_string(),
            state: None,
            open: Some(open),
        });
        if open {
            out.extend(children);
        }
    };

    let mut projects = Vec::new();
    let all = snapshot.projects();
    for project in &all {
        let up = project
            .containers
            .iter()
            .filter(|c| c.state.is_up())
            .count();
        let key = Key::Project(project.name.into());
        let open = is_open(&key);
        let row = Row {
            key,
            depth: 1,
            label: project.name.into(),
            detail: format!("{up} of {} running", project.containers.len()),
            state: None,
            open: Some(open),
        };
        let whole = keeps(&row);
        let children: Vec<Row> = project
            .containers
            .iter()
            .map(|c| container_row(c, 2, c.name.clone()))
            .filter(|row| whole || keeps(row))
            .collect();
        if whole || !children.is_empty() {
            projects.push(row);
            if open {
                projects.extend(children);
            }
        }
    }
    group(Group::Projects, all.len(), projects);

    let single: Vec<&Container> = snapshot
        .containers
        .iter()
        .filter(|c| c.project().is_none())
        .collect();
    group(
        Group::Containers,
        single.len(),
        single
            .iter()
            .map(|c| container_row(c, 1, c.name.clone()))
            .filter(&keeps)
            .collect(),
    );
    let leaf = |key: Key, label: String, detail: String| Row {
        key,
        depth: 1,
        label,
        detail,
        state: None,
        open: None,
    };
    group(
        Group::Images,
        snapshot.images.len(),
        snapshot
            .images
            .iter()
            .map(|i| {
                let name = i.reference();
                let label = name.clone().unwrap_or_else(|| short(&i.id).into());
                let id = if name.is_some() {
                    short(&i.id)
                } else {
                    "no name"
                };
                let detail = join(&[&i.size, id]);
                let id = i.id.clone();
                leaf(Key::Image { id, name }, label, detail)
            })
            .filter(&keeps)
            .collect(),
    );
    group(
        Group::Volumes,
        snapshot.volumes.len(),
        snapshot
            .volumes
            .iter()
            .map(|v| {
                leaf(
                    Key::Volume(v.name.clone()),
                    v.name.clone(),
                    v.driver.clone(),
                )
            })
            .filter(&keeps)
            .collect(),
    );
    group(
        Group::Networks,
        snapshot.networks.len(),
        snapshot
            .networks
            .iter()
            .map(|n| leaf(Key::Network(n.id.clone()), n.name.clone(), n.driver.clone()))
            .filter(&keeps)
            .collect(),
    );
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::tests::sample;

    fn text(rows: &[Row]) -> Vec<String> {
        rows.iter()
            .map(|r| format!("{}{} | {}", "  ".repeat(r.depth), r.label, r.detail))
            .collect()
    }

    #[test]
    fn a_projects_containers_are_under_it_alone() {
        let rows = rows(&sample(), &HashSet::new(), "");
        assert_eq!(
            text(&rows),
            [
                "Compose Projects | 1",
                "  shop | 1 of 2 running",
                "    shop-db-1 | exited (137) · img",
                "    shop-web-1 | unhealthy · img",
                "Containers | 2",
                "  weep-a | running · img · 127.0.0.1:18099->80/tcp",
                "  weep-b | created · img",
                "Images | 2",
                "Volumes | 1",
                "Networks | 2",
            ]
        );
    }

    #[test]
    fn rows_open_close_and_filter() {
        let toggled: HashSet<Key> = [
            Key::Group(Group::Images),
            Key::Group(Group::Containers),
            Key::Project("shop".into()),
        ]
        .into();
        assert_eq!(
            text(&rows(&sample(), &toggled, "")),
            [
                "Compose Projects | 1",
                "  shop | 1 of 2 running",
                "Containers | 2",
                "Images | 2",
                "  img:latest | 1.41MB · 77cc7e0ccb7c",
                "  41cc7e0ccb7c | 1.41MB · no name",
                "Volumes | 1",
                "Networks | 2",
            ]
        );
        // A filter opens what holds a match, whatever was closed.
        assert_eq!(
            text(&rows(&sample(), &toggled, "DB")),
            [
                "Compose Projects | 1",
                "  shop | 1 of 2 running",
                "    shop-db-1 | exited (137) · img",
            ]
        );
        assert!(rows(&sample(), &toggled, "nothing such").is_empty());
        assert!(rows(&Snapshot::default(), &toggled, "").is_empty());
    }
}
