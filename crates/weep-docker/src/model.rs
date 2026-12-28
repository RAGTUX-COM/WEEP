//! What the daemon holds, from the CLI's JSON lines. Each list is asked for
//! with a template that names only the fields read here: `{{json .}}` has
//! the daemon measure every container's files, and a field an older CLI
//! lacks would fail the whole call. A line that is no object is passed
//! over, a missing or `null` field is empty.

use crate::cli::{Docker, Error, READ_LIMIT};
use serde_json::{Map, Value};
use std::collections::BTreeMap;

/// The label Compose names a container's project with.
const PROJECT: &str = "com.docker.compose.project";
const SERVICE: &str = "com.docker.compose.service";
const NUMBER: &str = "com.docker.compose.container-number";

/// Where a container stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Created,
    Running,
    /// Running, its health check failing.
    Unhealthy,
    Paused,
    Restarting,
    Removing,
    /// Ended with this code, where the CLI says it.
    Exited(Option<i32>),
    Dead,
    Unknown,
}

impl State {
    /// By the CLI's `State` word and its `Status` line ("Up 3 seconds
    /// (unhealthy)", "Exited (137) 2 hours ago").
    pub fn read(state: &str, status: &str) -> State {
        let word = if state.is_empty() {
            // A CLI before 20.10 has no `State`.
            status.split_whitespace().next().unwrap_or_default()
        } else {
            state
        };
        match word.to_ascii_lowercase().as_str() {
            "running" | "up" if status.contains("(Paused)") => State::Paused,
            "running" | "up" if status.contains("(unhealthy)") => State::Unhealthy,
            "running" | "up" => State::Running,
            "created" => State::Created,
            "paused" => State::Paused,
            "restarting" => State::Restarting,
            "removing" | "removal" => State::Removing,
            "exited" => {
                let code = status
                    .split_once('(')
                    .and_then(|(_, rest)| rest.split_once(')'))
                    .and_then(|(code, _)| code.trim().parse().ok());
                State::Exited(code)
            }
            "dead" => State::Dead,
            _ => State::Unknown,
        }
    }

    /// Whether it has a process: it can be stopped.
    pub fn is_up(self) -> bool {
        matches!(
            self,
            State::Running | State::Unhealthy | State::Paused | State::Restarting
        )
    }

    /// The state in a word or two: never how long, which goes stale.
    pub fn words(self) -> String {
        match self {
            State::Created => "created".into(),
            State::Running => "running".into(),
            State::Unhealthy => "unhealthy".into(),
            State::Paused => "paused".into(),
            State::Restarting => "restarting".into(),
            State::Removing => "removing".into(),
            State::Exited(Some(code)) => format!("exited ({code})"),
            State::Exited(None) => "exited".into(),
            State::Dead => "dead".into(),
            State::Unknown => "unknown state".into(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Container {
    pub id: String,
    pub name: String,
    pub image: String,
    pub state: State,
    /// As the CLI prints them: `127.0.0.1:8080->80/tcp`.
    pub ports: String,
    pub labels: BTreeMap<String, String>,
}

impl Container {
    /// The Compose project it is of.
    pub fn project(&self) -> Option<&str> {
        self.label(PROJECT)
    }

    pub fn service(&self) -> Option<&str> {
        self.label(SERVICE)
    }

    fn label(&self, name: &str) -> Option<&str> {
        self.labels
            .get(name)
            .map(String::as_str)
            .filter(|v| !v.is_empty())
    }

    fn number(&self) -> u32 {
        self.label(NUMBER).and_then(|n| n.parse().ok()).unwrap_or(0)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Image {
    pub id: String,
    pub repository: String,
    pub tag: String,
    pub size: String,
}

impl Image {
    /// `repository:tag`, `None` for an image without a name.
    pub fn reference(&self) -> Option<String> {
        let named = |s: &str| !s.is_empty() && s != "<none>";
        match (named(&self.repository), named(&self.tag)) {
            (true, true) => Some(format!("{}:{}", self.repository, self.tag)),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Volume {
    pub name: String,
    pub driver: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Network {
    pub id: String,
    pub name: String,
    pub driver: String,
}

impl Network {
    /// Docker's own, which it refuses to delete.
    pub fn predefined(&self) -> bool {
        matches!(self.name.as_str(), "bridge" | "host" | "none" | "nat")
    }
}

/// What the daemon held when it was asked.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Snapshot {
    pub containers: Vec<Container>,
    pub images: Vec<Image>,
    pub volumes: Vec<Volume>,
    pub networks: Vec<Network>,
}

/// A Compose project: its containers, by service.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Project<'a> {
    pub name: &'a str,
    pub containers: Vec<&'a Container>,
}

const CONTAINERS: &[&str] = &["ID", "Names", "Image", "State", "Status", "Ports", "Labels"];
const IMAGES: &[&str] = &["ID", "Repository", "Tag", "Size"];
const VOLUMES: &[&str] = &["Name", "Driver"];
const NETWORKS: &[&str] = &["ID", "Name", "Driver"];

/// The template that prints `fields` of each entry as a line of JSON.
fn template(fields: &[&str]) -> String {
    let fields: Vec<String> = fields
        .iter()
        .map(|f| format!("\"{f}\":{{{{json .{f}}}}}"))
        .collect();
    format!("{{{}}}", fields.join(","))
}

fn objects(text: &str) -> impl Iterator<Item = Map<String, Value>> + '_ {
    text.lines()
        .filter_map(|line| match serde_json::from_str(line.trim()) {
            Ok(Value::Object(map)) => Some(map),
            _ => None,
        })
}

fn field(map: &Map<String, Value>, name: &str) -> String {
    match map.get(name) {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Number(n)) => n.to_string(),
        Some(Value::Bool(b)) => b.to_string(),
        // Podman's `docker` prints a container's names as a list.
        Some(Value::Array(list)) => {
            let words: Vec<&str> = list.iter().filter_map(Value::as_str).collect();
            words.join(",")
        }
        _ => String::new(),
    }
}

/// `a=b,c=d`: a value may hold commas (Compose's list of files), so a part
/// without `=` goes on with the value before it.
fn labels(value: Option<&Value>) -> BTreeMap<String, String> {
    let mut out: BTreeMap<String, String> = BTreeMap::new();
    match value {
        Some(Value::Object(map)) => {
            for (k, v) in map {
                out.insert(k.clone(), v.as_str().unwrap_or_default().into());
            }
        }
        Some(Value::String(text)) => {
            let mut last: Option<String> = None;
            for part in text.split(',') {
                match (part.split_once('='), &last) {
                    (Some((k, v)), _) => {
                        out.insert(k.into(), v.into());
                        last = Some(k.into());
                    }
                    (None, Some(k)) => {
                        if let Some(v) = out.get_mut(k) {
                            v.push(',');
                            v.push_str(part);
                        }
                    }
                    (None, None) => {}
                }
            }
        }
        _ => {}
    }
    out
}

/// `docker ps`' lines.
pub fn containers(text: &str) -> Vec<Container> {
    objects(text)
        .map(|o| Container {
            id: field(&o, "ID"),
            // Links name a container a second time (`web/db`).
            name: {
                let names = field(&o, "Names");
                let own = names.split(',').find(|n| !n.contains('/'));
                own.or_else(|| names.split(',').next())
                    .unwrap_or_default()
                    .to_string()
            },
            image: field(&o, "Image"),
            state: State::read(&field(&o, "State"), &field(&o, "Status")),
            ports: field(&o, "Ports"),
            labels: labels(o.get("Labels")),
        })
        .filter(|c| !c.id.is_empty())
        .collect()
}

pub fn images(text: &str) -> Vec<Image> {
    objects(text)
        .map(|o| Image {
            id: field(&o, "ID"),
            repository: field(&o, "Repository"),
            tag: field(&o, "Tag"),
            size: field(&o, "Size"),
        })
        .filter(|i| !i.id.is_empty())
        .collect()
}

pub fn volumes(text: &str) -> Vec<Volume> {
    objects(text)
        .map(|o| Volume {
            name: field(&o, "Name"),
            driver: field(&o, "Driver"),
        })
        .filter(|v| !v.name.is_empty())
        .collect()
}

pub fn networks(text: &str) -> Vec<Network> {
    objects(text)
        .map(|o| Network {
            id: field(&o, "ID"),
            name: field(&o, "Name"),
            driver: field(&o, "Driver"),
        })
        .filter(|n| !n.id.is_empty())
        .collect()
}

impl Snapshot {
    /// Asks the daemon for the four lists at once.
    pub fn read(docker: &Docker) -> Result<Snapshot, Error> {
        let ask = |args: &[&str], fields: &[&str]| {
            let format = template(fields);
            let mut args = args.to_vec();
            args.extend(["--format", &format]);
            docker.run(&args, READ_LIMIT)
        };
        let (containers_text, images_text, volumes_text, networks_text) =
            std::thread::scope(|scope| {
                let images = scope.spawn(|| ask(&["images", "--no-trunc"], IMAGES));
                let volumes = scope.spawn(|| ask(&["volume", "ls"], VOLUMES));
                let networks = scope.spawn(|| ask(&["network", "ls", "--no-trunc"], NETWORKS));
                let containers = ask(&["ps", "-a", "--no-trunc"], CONTAINERS);
                let join = |handle: std::thread::ScopedJoinHandle<'_, Result<String, Error>>| {
                    handle
                        .join()
                        .unwrap_or_else(|_| Err(Error::Said("the call failed".into())))
                };
                (containers, join(images), join(volumes), join(networks))
            });
        let mut snapshot = Snapshot {
            containers: containers(&containers_text?),
            images: images(&images_text?),
            volumes: volumes(&volumes_text?),
            networks: networks(&networks_text?),
        };
        snapshot.sort();
        Ok(snapshot)
    }

    /// Each list by name, whatever order the daemon has: a row does not
    /// move when its container starts.
    fn sort(&mut self) {
        self.containers.sort_by(|a, b| a.name.cmp(&b.name));
        // Images without a name last.
        self.images.sort_by_key(|i| {
            let name = i.reference();
            (name.is_none(), name, i.id.clone())
        });
        self.volumes.sort_by(|a, b| a.name.cmp(&b.name));
        self.networks.sort_by(|a, b| a.name.cmp(&b.name));
    }

    /// The Compose projects that have containers, by name.
    pub fn projects(&self) -> Vec<Project<'_>> {
        let mut by_name: BTreeMap<&str, Vec<&Container>> = BTreeMap::new();
        for container in &self.containers {
            if let Some(project) = container.project() {
                by_name.entry(project).or_default().push(container);
            }
        }
        by_name
            .into_iter()
            .map(|(name, mut containers)| {
                containers.sort_by_key(|c| (c.service().map(str::to_string), c.number()));
                Project { name, containers }
            })
            .collect()
    }

    pub fn container(&self, id: &str) -> Option<&Container> {
        self.containers.iter().find(|c| c.id == id)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// Docker 29.10.2's lines (shortened).
    pub(crate) fn sample() -> Snapshot {
        let mut s = Snapshot {
            containers: containers(concat!(
                r#"{"ID":"e341662f99cd","Names":"weep-b","Image":"img","State":"created","Status":"Created","Ports":"","Labels":"cc.weep.test=1"}"#,
                "\n",
                "WARNING: something the CLI says\n",
                r#"{"ID":"882d15864bf1","Names":"weep-a","Image":"img","State":"running","Status":"Up Less than a second","Ports":"127.0.0.1:18099->80/tcp","Labels":""}"#,
                "\n",
                r#"{"ID":"a1f74c5d13c6","Names":"shop-web-1","Image":"img","State":"running","Status":"Up 3 seconds (unhealthy)","Ports":"","Labels":"com.docker.compose.project=shop,com.docker.compose.project.config_files=/w/a.yaml,/w/b.yaml,com.docker.compose.service=web,com.docker.compose.container-number=1"}"#,
                "\n",
                r#"{"ID":"9ff7373da831","Names":"shop-db-1","Image":"img","State":"exited","Status":"Exited (137) 2 hours ago","Ports":null,"Labels":"com.docker.compose.project=shop,com.docker.compose.service=db"}"#,
                "\n",
            )),
            images: images(concat!(
                r#"{"ID":"sha256:41cc7e0ccb7c9aaa4b8d","Repository":"<none>","Tag":"<none>","Size":"1.41MB"}"#,
                "\n",
                r#"{"ID":"sha256:77cc7e0ccb7c9aaa4b8d","Repository":"img","Tag":"latest","Size":"1.41MB"}"#,
                "\n",
            )),
            volumes: volumes(r#"{"Name":"data","Driver":"local"}"#),
            networks: networks(concat!(
                r#"{"ID":"96f8c325","Name":"shop_default","Driver":"bridge"}"#,
                "\n",
                r#"{"ID":"66b7885d","Name":"bridge","Driver":"bridge"}"#,
                "\n",
            )),
        };
        s.sort();
        s
    }

    #[test]
    fn the_clis_lines_are_read_tolerantly() {
        let s = sample();
        let names: Vec<&str> = s.containers.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(names, ["shop-db-1", "shop-web-1", "weep-a", "weep-b"]);
        assert_eq!(s.containers[0].state, State::Exited(Some(137)));
        assert_eq!(s.containers[1].state, State::Unhealthy);
        assert_eq!(s.containers[2].state, State::Running);
        assert_eq!(s.containers[3].state, State::Created);
        assert_eq!(s.containers[2].ports, "127.0.0.1:18099->80/tcp");
        // A label's value with a comma in it.
        assert_eq!(
            s.containers[1].labels["com.docker.compose.project.config_files"],
            "/w/a.yaml,/w/b.yaml"
        );
        assert_eq!(s.images[0].reference().as_deref(), Some("img:latest"));
        assert_eq!(s.images[1].reference(), None);
        assert!(s.networks[0].predefined() && !s.networks[1].predefined());
        // Rubbish and missing fields give nothing, never a failure.
        assert!(containers("[]\n{}\nnull\n\"x\"\n").is_empty());
        let bare = containers(r#"{"ID":"1"}"#);
        assert_eq!(bare[0].state, State::Unknown);
        let podman = containers(r#"{"ID":"1","Names":["pod"],"Labels":{"a":"b"}}"#);
        assert_eq!(
            (podman[0].name.as_str(), &podman[0].labels["a"][..]),
            ("pod", "b")
        );
        let linked = containers(r#"{"ID":"1","Names":"web/db,db"}"#);
        assert_eq!(linked[0].name, "db");
    }

    #[test]
    fn a_state_is_read_from_either_field() {
        assert_eq!(State::read("", "Up 3 minutes"), State::Running);
        assert_eq!(
            State::read("", "Exited (0) 1 second ago"),
            State::Exited(Some(0))
        );
        assert_eq!(
            State::read("paused", "Up 3 minutes (Paused)"),
            State::Paused
        );
        assert_eq!(State::read("", "Up 3 minutes (Paused)"), State::Paused);
        assert_eq!(
            State::read("running", "Up 1 second (health: starting)"),
            State::Running
        );
        assert!(State::Restarting.is_up() && !State::Dead.is_up());
        assert_eq!(State::Exited(Some(1)).words(), "exited (1)");
    }

    #[test]
    fn compose_projects_are_their_containers_by_service() {
        let s = sample();
        let projects = s.projects();
        assert_eq!(projects.len(), 1);
        assert_eq!(projects[0].name, "shop");
        let services: Vec<_> = projects[0].containers.iter().map(|c| c.service()).collect();
        assert_eq!(services, [Some("db"), Some("web")]);
    }

    #[test]
    fn a_template_names_its_fields_alone() {
        assert_eq!(
            template(VOLUMES),
            r#"{"Name":{{json .Name}},"Driver":{{json .Driver}}}"#
        );
    }
}
