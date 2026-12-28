//! What is done to a row: the CLI's arguments for each act, and the words
//! a deletion is asked with. Every act names its object by id or name;
//! none works by a filter.

use crate::cli::{Docker, Error, ACT_LIMIT, READ_LIMIT};
use crate::model::{Snapshot, State};
use crate::tree::Key;
use std::path::PathBuf;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Act {
    Start,
    Stop,
    Restart,
    Delete,
}

impl Act {
    pub fn label(self) -> &'static str {
        match self {
            Act::Start => "Start",
            Act::Stop => "Stop",
            Act::Restart => "Restart",
            Act::Delete => "Delete",
        }
    }

    /// What a row says while the act runs.
    pub fn going(self) -> &'static str {
        match self {
            Act::Start => "starting…",
            Act::Stop => "stopping…",
            Act::Restart => "restarting…",
            Act::Delete => "deleting…",
        }
    }
}

/// The acts `key` can take as things stand.
pub fn offered(key: &Key, snapshot: &Snapshot) -> Vec<Act> {
    match key {
        Key::Group(_) => vec![],
        Key::Container(id) => match snapshot.container(id).map(|c| c.state) {
            None | Some(State::Removing) => vec![],
            Some(state) if state.is_up() => vec![Act::Stop, Act::Restart, Act::Delete],
            Some(_) => vec![Act::Start, Act::Delete],
        },
        Key::Project(name) => {
            let projects = snapshot.projects();
            let Some(project) = projects.iter().find(|p| p.name == name) else {
                return vec![];
            };
            let up = project
                .containers
                .iter()
                .filter(|c| c.state.is_up())
                .count();
            let mut acts = Vec::new();
            if up < project.containers.len() {
                acts.push(Act::Start);
            }
            if up > 0 {
                acts.extend([Act::Stop, Act::Restart]);
            }
            acts.push(Act::Delete);
            acts
        }
        Key::Image { .. } | Key::Volume(_) => vec![Act::Delete],
        Key::Network(id) => {
            let own = snapshot
                .networks
                .iter()
                .any(|n| n.id == *id && !n.predefined());
            if own {
                vec![Act::Delete]
            } else {
                vec![]
            }
        }
    }
}

/// The calls that do `act` to `key`, in order.
pub fn calls(key: &Key, act: Act, snapshot: &Snapshot) -> Vec<Vec<String>> {
    let line = |words: &[&str]| words.iter().map(|w| w.to_string()).collect::<Vec<_>>();
    match (key, act) {
        (Key::Container(id), Act::Start) => vec![line(&["start", id])],
        (Key::Container(id), Act::Stop) => vec![line(&["stop", id])],
        (Key::Container(id), Act::Restart) => vec![line(&["restart", id])],
        // Stopped first, by its own signal and grace: `rm -f` kills. Its
        // volumes stay, those without a name too.
        (Key::Container(id), Act::Delete) => {
            let up = snapshot.container(id).is_some_and(|c| c.state.is_up());
            let mut out = Vec::new();
            if up {
                out.push(line(&["stop", id]));
            }
            out.push(line(&["rm", id]));
            out
        }
        (Key::Project(name), act) => {
            // `down` takes the containers and the networks, not the volumes.
            let verb = match act {
                Act::Start => "start",
                Act::Stop => "stop",
                Act::Restart => "restart",
                Act::Delete => "down",
            };
            vec![line(&["compose", "-p", name, verb])]
        }
        // By its name where it has one: another name keeps the image.
        (Key::Image { id, name }, Act::Delete) => {
            vec![line(&["rmi", name.as_deref().unwrap_or(id)])]
        }
        (Key::Volume(name), Act::Delete) => vec![line(&["volume", "rm", name])],
        (Key::Network(id), Act::Delete) => vec![line(&["network", "rm", id])],
        _ => vec![],
    }
}

/// The folder Compose is called in for a project known by its name alone:
/// the drive's root, since it reads a `compose.yaml` in the folder it is in
/// or any above it.
pub fn neutral_folder() -> PathBuf {
    let temp = std::env::temp_dir();
    temp.ancestors()
        .last()
        .map(|p| p.to_path_buf())
        .unwrap_or(temp)
}

/// Runs `calls` one after another; the first that fails ends it.
pub fn run(docker: &Docker, calls: &[Vec<String>]) -> Result<(), Error> {
    let folder = neutral_folder();
    for call in calls {
        docker.run_in(call, Some(&folder), ACT_LIMIT)?;
    }
    Ok(())
}

/// The title and the message of the question before a deletion.
pub fn delete_question(key: &Key, snapshot: &Snapshot) -> Option<(String, String)> {
    Some(match key {
        Key::Group(_) => return None,
        Key::Container(id) => {
            let container = snapshot.container(id)?;
            let first = if container.state.is_up() {
                "It is running and will be stopped first. "
            } else {
                ""
            };
            (
                "Delete Container".into(),
                format!(
                    "Delete the container '{}'? {first}What it wrote outside its volumes is lost.",
                    container.name
                ),
            )
        }
        Key::Project(name) => {
            let projects = snapshot.projects();
            let count = projects.iter().find(|p| p.name == name)?.containers.len();
            let containers = if count == 1 {
                "its container".to_string()
            } else {
                format!("its {count} containers")
            };
            (
                "Delete Compose Project".into(),
                format!(
                    "Stop and delete '{name}', {containers} and its networks? Its volumes and images stay."
                ),
            )
        }
        Key::Image { id, name } => (
            "Delete Image".into(),
            format!(
                "Delete the image '{}'?",
                name.as_deref().unwrap_or(crate::tree::short(id))
            ),
        ),
        Key::Volume(name) => (
            "Delete Volume".into(),
            format!("Delete the volume '{name}'? The data in it is lost."),
        ),
        Key::Network(id) => {
            let network = snapshot.networks.iter().find(|n| n.id == *id)?;
            (
                "Delete Network".into(),
                format!("Delete the network '{}'?", network.name),
            )
        }
    })
}

/// What "Copy ID" copies: an id, or the name of what has none.
pub fn id_of(key: &Key) -> Option<&str> {
    match key {
        Key::Group(_) => None,
        Key::Container(id) | Key::Network(id) | Key::Image { id, .. } => Some(id),
        Key::Project(name) | Key::Volume(name) => Some(name),
    }
}

/// The arguments that follow the logs of a container or a project.
pub fn logs(key: &Key) -> Option<Vec<String>> {
    let words: Vec<&str> = match key {
        Key::Container(id) => vec!["logs", "--follow", "--tail", "1000", id],
        Key::Project(name) => vec!["compose", "-p", name, "logs", "--follow", "--tail", "1000"],
        _ => return None,
    };
    Some(words.into_iter().map(str::to_string).collect())
}

/// The arguments that open a shell in a running container: Bash where it
/// has it, else `sh`.
pub fn shell(id: &str) -> Vec<String> {
    const FIND: &str = "if command -v bash >/dev/null 2>&1; then exec bash; else exec sh; fi";
    ["exec", "-it", id, "sh", "-c", FIND]
        .map(str::to_string)
        .to_vec()
}

/// What Docker knows of a row's object, as JSON.
pub fn inspect(docker: &Docker, key: &Key) -> Result<String, Error> {
    let args = inspect_args(key).ok_or_else(|| Error::Said("Nothing to inspect".into()))?;
    docker.run(&args, READ_LIMIT)
}

/// Whether [`inspect`] has an answer for it (Compose has no such call).
pub fn inspects(key: &Key) -> bool {
    inspect_args(key).is_some()
}

fn inspect_args(key: &Key) -> Option<[&str; 4]> {
    let (kind, id) = match key {
        Key::Container(id) => ("container", id),
        Key::Image { id, .. } => ("image", id),
        Key::Volume(name) => ("volume", name),
        Key::Network(id) => ("network", id),
        Key::Group(_) | Key::Project(_) => return None,
    };
    Some(["inspect", "--type", kind, id])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::tests::sample;
    use crate::tree::Group;

    fn container(id: &str) -> Key {
        Key::Container(id.into())
    }

    fn lines(key: &Key, act: Act) -> Vec<String> {
        calls(key, act, &sample())
            .iter()
            .map(|c| c.join(" "))
            .collect()
    }

    #[test]
    fn a_row_offers_what_its_state_allows() {
        let s = sample();
        use Act::*;
        assert_eq!(
            offered(&container("882d15864bf1"), &s),
            [Stop, Restart, Delete]
        );
        assert_eq!(offered(&container("e341662f99cd"), &s), [Start, Delete]);
        assert_eq!(offered(&container("gone"), &s), []);
        assert_eq!(
            offered(&Key::Project("shop".into()), &s),
            [Start, Stop, Restart, Delete]
        );
        assert_eq!(offered(&Key::Group(Group::Images), &s), []);
        // Docker's own network stays.
        assert_eq!(offered(&Key::Network("66b7885d".into()), &s), []);
        assert_eq!(offered(&Key::Network("96f8c325".into()), &s), [Delete]);
    }

    #[test]
    fn each_act_names_its_object() {
        assert_eq!(
            lines(&container("882d15864bf1"), Act::Delete),
            ["stop 882d15864bf1", "rm 882d15864bf1"]
        );
        assert_eq!(
            lines(&container("e341662f99cd"), Act::Delete),
            ["rm e341662f99cd"]
        );
        assert_eq!(
            lines(&Key::Project("shop".into()), Act::Delete),
            ["compose -p shop down"]
        );
        let image = |name: Option<&str>| Key::Image {
            id: "sha256:77".into(),
            name: name.map(str::to_string),
        };
        assert_eq!(lines(&image(Some("img:1")), Act::Delete), ["rmi img:1"]);
        assert_eq!(lines(&image(None), Act::Delete), ["rmi sha256:77"]);
        assert!(lines(&image(None), Act::Stop).is_empty());
        assert_eq!(id_of(&image(Some("img:1"))), Some("sha256:77"));
        assert!(!inspects(&Key::Project("shop".into())));
    }

    #[test]
    fn a_question_says_what_is_lost() {
        let s = sample();
        let (title, text) = delete_question(&container("882d15864bf1"), &s).unwrap();
        assert_eq!(title, "Delete Container");
        assert!(text.contains("'weep-a'") && text.contains("stopped first"));
        let (_, text) = delete_question(&container("e341662f99cd"), &s).unwrap();
        assert!(!text.contains("stopped"));
        let (_, text) = delete_question(&Key::Project("shop".into()), &s).unwrap();
        assert!(text.contains("2 containers") && text.contains("volumes"));
        assert!(delete_question(&Key::Volume("data".into()), &s)
            .unwrap()
            .1
            .contains("data in it is lost"));
        assert_eq!(delete_question(&container("gone"), &s), None);
    }

    #[test]
    fn the_neutral_folder_has_no_parent() {
        assert_eq!(neutral_folder().parent(), None);
    }
}
