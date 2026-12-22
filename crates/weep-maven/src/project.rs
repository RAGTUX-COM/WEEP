//! A Maven project (a `pom.xml` and the modules it lists) as a
//! `weep_cargo::build::Project` (the Java and Kotlin pack's rung 5,
//! `docs/java.md`): read from the files alone ([`crate::pom`]), nothing
//! run; Maven's effective model (inherited plugins, managed versions) is
//! not computed.
//!
//! The tree, under each module (its artifactId, `groupId:version`): the
//! lifecycle's phases ([`crate::pom::PHASES`]), the plugins the file
//! declares with the goals its executions name (as far as the file tells:
//! a goal a plugin binds by itself is not listed), its dependencies, its
//! modules nested; the root's profiles as check boxes.
//!
//! What a node starts, each only on the user's click (rule 4): a phase or a
//! goal of the reactor's root or of one module (`-pl <module>`), with the
//! profiles chosen (`-P`) and Fleet's `maven.user.settings` (`-s`);
//! **Reload project** (`mvn validate`: Maven reads the whole model,
//! fetching parents and imported BOMs it lacks) and **Download
//! dependencies** (`mvn dependency:go-offline`), after which the projects
//! are read again. These may use the network: they are the user's own
//! (decision 10); what WEEP starts by itself never runs Maven.
//!
//! Each is a `command` row of the program [`program`] picks, in the
//! reactor's folder, under the workspace's JDK (the toolchain's resolver
//! gives `JAVA_HOME`). At the join these become Fleet's `maven` rows (lane
//! B's run type).

use crate::pom::{Place, Pom, PHASES};
use crate::program;
use serde_json::{json, Map, Value};
use std::borrow::Cow;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use weep_cargo::build::{
    Action, ActionKind, Check, Choices, Icon, Launch, Loaded, Node, Project, Words,
};

/// What the build tool's tool says and shows for Maven (WEEP's words, an
/// estimate: Fleet has no Maven tool, IDEA's was not seen live). The icon
/// is the pack's Java file icon, the glyph the tui skin's.
pub const WORDS: Words = Words {
    name: Cow::Borrowed("Maven"),
    icon: Cow::Borrowed("weep/file-java"),
    glyph: Cow::Borrowed("▼"),
    units: Cow::Borrowed("Modules"),
    options: Cow::Borrowed("More"),
    empty: Cow::Borrowed("Open a folder with a pom.xml to see its modules"),
    failed: Cow::Borrowed("pom.xml was not read"),
    loading: Cow::Borrowed("Reading pom.xml…"),
    refused: Cow::Borrowed("Not changed"),
};

/// How deep modules are followed (an estimate).
const DEPTH: usize = 8;

/// The Maven program a project's rows start.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Program {
    /// What the row names: an absolute path, or `mvn` for `PATH`'s.
    pub program: String,
    pub how: How,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum How {
    /// The project's `mvnw`, its distribution downloaded.
    Wrapper,
    /// The project's `mvnw`, which downloads its distribution from this
    /// URL on the first click.
    WrapperDownloads(String),
    /// Fleet's `maven.home`.
    Home,
    /// `mvn` on `PATH` (or, found nowhere, the bare name).
    Path,
}

/// The wrapper's script in `root`.
pub fn wrapper(root: &Path) -> Option<PathBuf> {
    let name = if cfg!(windows) { "mvnw.cmd" } else { "mvnw" };
    Some(root.join(name)).filter(|p| p.is_file())
}

/// The wrapper's distribution URL (`.mvn/wrapper/maven-wrapper.properties`).
pub fn wrapper_url(root: &Path) -> Option<String> {
    let text = std::fs::read_to_string(root.join(".mvn/wrapper/maven-wrapper.properties")).ok()?;
    program::property(&text, "distributionUrl")
}

/// The wrapper's downloaded distribution's `mvn`, where it is
/// (`$MAVEN_USER_HOME/wrapper/dists/<name>/<hash>/…`, `~/.m2` unless
/// `MAVEN_USER_HOME` says).
pub fn wrapper_installed(url: &str, user_home: &Path) -> Option<PathBuf> {
    let name = program::distribution_name(url)?;
    let dists = user_home.join("wrapper").join("dists");
    let bare = name.strip_suffix("-bin").unwrap_or(&name).to_string();
    [name, bare]
        .iter()
        .find_map(|n| program::installed_below(&dists.join(n), "mvn"))
}

fn maven_user_home() -> Option<PathBuf> {
    std::env::var_os("MAVEN_USER_HOME")
        .map(PathBuf::from)
        .or_else(|| program::home_dir().map(|h| h.join(".m2")))
}

/// The program for a project in `root`, `home` being Fleet's `maven.home`.
pub fn program(root: &Path, home: Option<&str>) -> Program {
    let wrapper = wrapper(root);
    if let Some(w) = &wrapper {
        let url = wrapper_url(root);
        let installed = url
            .as_deref()
            .zip(maven_user_home())
            .and_then(|(u, h)| wrapper_installed(u, &h));
        if installed.is_some() {
            return Program {
                program: w.display().to_string(),
                how: How::Wrapper,
            };
        }
    }
    let bin = if cfg!(windows) { "mvn.cmd" } else { "mvn" };
    if let Some(h) = home.filter(|h| !h.is_empty()) {
        let p = Path::new(h).join("bin").join(bin);
        if p.is_file() {
            return Program {
                program: p.display().to_string(),
                how: How::Home,
            };
        }
    }
    if program::on_path("mvn").is_none() {
        if let Some(w) = wrapper {
            return Program {
                program: w.display().to_string(),
                how: How::WrapperDownloads(wrapper_url(root).unwrap_or_default()),
            };
        }
    }
    Program {
        program: "mvn".into(),
        how: How::Path,
    }
}

/// A module as read.
#[derive(Clone, Debug)]
pub struct Module {
    pub dir: PathBuf,
    /// Its folder relative to the reactor's (`.`, `core`, `web/api`).
    pub rel: String,
    pub pom: Pom,
    /// Its modules' `rel`s.
    pub modules: Vec<String>,
    /// The profile that lists it, where one does.
    pub profile: Option<String>,
}

/// What was read at one reactor root.
#[derive(Debug)]
pub struct MavenProject {
    root: PathBuf,
    modules: Vec<Module>,
    /// Module lines whose folder holds no `pom.xml`.
    missing: Vec<String>,
}

fn rel_of(root: &Path, dir: &Path) -> String {
    match dir.strip_prefix(root) {
        Ok(r) if r.as_os_str().is_empty() => ".".into(),
        Ok(r) => r.to_string_lossy().replace('\\', "/"),
        Err(_) => dir.display().to_string(),
    }
}

/// `path` without its `.` parts and with each `..` taking its parent away.
fn normal(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for part in path.components() {
        match part {
            std::path::Component::CurDir => {}
            std::path::Component::ParentDir => {
                out.pop();
            }
            other => out.push(other),
        }
    }
    out
}

/// A `<module>`'s folder (a module may name its `pom.xml` itself).
fn module_dir(dir: &Path, line: &str) -> PathBuf {
    let p = normal(&dir.join(line));
    if p.extension().is_some_and(|e| e == "xml") {
        p.parent().map(Path::to_path_buf).unwrap_or(p)
    } else {
        p
    }
}

/// Every module line of a POM: its own, then its profiles'.
fn module_lines(pom: &Pom) -> Vec<(String, Option<String>)> {
    pom.modules
        .iter()
        .map(|m| (m.clone(), None))
        .chain(pom.profiles.iter().flat_map(|p| {
            p.modules
                .iter()
                .map(move |m| (m.clone(), Some(p.id.clone())))
        }))
        .collect()
}

/// The reactor's root for a POM in `dir`: the outermost folder above whose
/// POM lists the one below as a module.
pub fn reactor_root(dir: &Path) -> PathBuf {
    let mut root = normal(dir);
    while let Some(parent) = root.parent() {
        let Ok(text) = std::fs::read_to_string(parent.join("pom.xml")) else {
            break;
        };
        let pom = Pom::parse(&text);
        let lists = module_lines(&pom)
            .iter()
            .any(|(m, _)| module_dir(parent, m) == root);
        if !lists {
            break;
        }
        root = parent.to_path_buf();
    }
    root
}

/// The project of the reactor the `pom.xml` in `dir` belongs to.
pub fn load(dir: &Path) -> Loaded {
    let root = reactor_root(dir);
    let text =
        std::fs::read_to_string(root.join("pom.xml")).map_err(|e| format!("pom.xml: {e}"))?;
    let pom = Pom::parse(&text);
    if pom.artifact.is_none() {
        return Err("pom.xml: no <project> with an <artifactId>".into());
    }
    let mut project = MavenProject {
        root: root.clone(),
        modules: Vec::new(),
        missing: Vec::new(),
    };
    project.read(&root, pom, None, 0);
    Ok(Arc::new(project))
}

impl MavenProject {
    fn read(&mut self, dir: &Path, pom: Pom, profile: Option<String>, depth: usize) {
        let rel = rel_of(&self.root, dir);
        if self.modules.iter().any(|m| m.rel == rel) {
            return;
        }
        let ix = self.modules.len();
        self.modules.push(Module {
            dir: dir.to_path_buf(),
            rel: rel.clone(),
            pom: pom.clone(),
            modules: Vec::new(),
            profile,
        });
        if depth >= DEPTH {
            return;
        }
        for (line, profile) in module_lines(&pom) {
            let child = module_dir(dir, &line);
            match std::fs::read_to_string(child.join("pom.xml")) {
                Ok(text) => {
                    let child_rel = rel_of(&self.root, &child);
                    if !self.modules[ix].modules.contains(&child_rel) {
                        self.modules[ix].modules.push(child_rel);
                    }
                    self.read(&child, Pom::parse(&text), profile, depth + 1);
                }
                Err(_) => {
                    let said = if rel == "." {
                        line.clone()
                    } else {
                        format!("{rel}/{line}")
                    };
                    if !self.missing.contains(&said) {
                        self.missing.push(said);
                    }
                }
            }
        }
    }

    fn module(&self, rel: &str) -> Option<&Module> {
        self.modules.iter().find(|m| m.rel == rel)
    }

    pub fn modules(&self) -> &[Module] {
        &self.modules
    }

    /// The root's profiles chosen: an explicit choice, else whether it is
    /// active by default.
    fn profile_on(&self, choices: &Choices, id: &str) -> bool {
        match choices
            .get("profiles")
            .and_then(|p| p.get(id))
            .and_then(Value::as_bool)
        {
            Some(on) => on,
            None => self.modules[0]
                .pom
                .profiles
                .iter()
                .any(|p| p.id == id && p.active_by_default),
        }
    }

    /// The arguments every row gets: `-P` with the profiles whose choice
    /// differs from their default, `-s` with Fleet's
    /// `maven.user.settings`.
    fn common_args(&self, choices: &Choices) -> Vec<String> {
        let mut out = Vec::new();
        let profiles: Vec<String> = self.modules[0]
            .pom
            .profiles
            .iter()
            .filter(|p| !p.id.is_empty())
            .filter_map(
                |p| match (self.profile_on(choices, &p.id), p.active_by_default) {
                    (true, false) => Some(p.id.clone()),
                    (false, true) => Some(format!("!{}", p.id)),
                    _ => None,
                },
            )
            .collect();
        if !profiles.is_empty() {
            out.push("-P".into());
            out.push(profiles.join(","));
        }
        if let Some(s) = choices
            .get("userSettings")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
        {
            out.push("-s".into());
            out.push(s.to_string());
        }
        out
    }

    fn program(&self, choices: &Choices) -> Program {
        program(&self.root, choices.get("home").and_then(Value::as_str))
    }

    /// The row of `mvn <args>` in the reactor's folder.
    fn row(&self, choices: &Choices, name: String, rel: &str, goals: &[&str]) -> Value {
        let mut args = self.common_args(choices);
        if rel != "." {
            args.push("-pl".into());
            args.push(rel.to_string());
        }
        args.extend(goals.iter().map(|g| g.to_string()));
        maven_row(&name, &self.program(choices).program, &args, &self.root)
    }

    fn module_node(&self, m: &Module, choices: &Choices) -> Node {
        let rel = &m.rel;
        let pom = &m.pom;
        let mut children = Vec::new();
        let phases = PHASES
            .iter()
            .map(|p| Node {
                id: format!("phase:{rel}:{p}"),
                label: p.to_string(),
                icon: Some(Icon::Script),
                actions: vec![run("run", format!("mvn {p}"))],
                ..Node::default()
            })
            .collect();
        children.extend(group(format!("phases:{rel}"), "Lifecycle", phases, false));
        let plugins: Vec<Node> = pom
            .coordinates
            .iter()
            .filter(|c| c.place == Place::Plugin)
            .filter_map(|c| {
                let key = c.key()?;
                let call = c.prefix().unwrap_or_else(|| match &c.version {
                    Some(v) => format!("{key}:{}", v.text),
                    None => key.clone(),
                });
                let goals = c
                    .goals
                    .iter()
                    .map(|g| Node {
                        id: format!("goal:{rel}:{key}:{g}"),
                        label: format!("{call}:{g}"),
                        icon: Some(Icon::Script),
                        actions: vec![run("run", format!("mvn {call}:{g}"))],
                        ..Node::default()
                    })
                    .collect();
                Some(Node {
                    id: format!("plugin:{rel}:{key}"),
                    label: call.clone(),
                    note: c
                        .version
                        .as_ref()
                        .map(|v| v.text.clone())
                        .unwrap_or_default(),
                    icon: Some(Icon::BuildStep),
                    tip: Some(key),
                    children: goals,
                    ..Node::default()
                })
            })
            .collect();
        children.extend(group(format!("plugins:{rel}"), "Plugins", plugins, true));
        let deps: Vec<Node> = pom
            .coordinates
            .iter()
            .enumerate()
            .filter(|(_, c)| c.place == Place::Dependency)
            .map(|(ix, c)| {
                let mut note = c
                    .version
                    .as_ref()
                    .map(|v| v.text.clone())
                    .unwrap_or_default();
                if let Some(s) = &c.scope {
                    note = if note.is_empty() {
                        s.clone()
                    } else {
                        format!("{note} · {s}")
                    };
                }
                Node {
                    id: format!("dep:{rel}:{ix}"),
                    label: c.key().unwrap_or_else(|| c.artifact.text.clone()),
                    note,
                    icon: Some(Icon::Library),
                    tip: c.profile.as_ref().map(|p| format!("profile {p}")),
                    ..Node::default()
                }
            })
            .collect();
        children.extend(group(format!("deps:{rel}"), "Dependencies", deps, true));
        let modules: Vec<Node> = m
            .modules
            .iter()
            .filter_map(|r| self.module(r))
            .filter(|c| {
                c.profile
                    .as_ref()
                    .is_none_or(|p| self.profile_on(choices, p))
            })
            .map(|c| self.module_node(c, choices))
            .collect();
        children.extend(group(format!("modules:{rel}"), "Modules", modules, true));
        let mut note = Vec::new();
        if let Some(g) = pom.group_id() {
            note.push(match pom.version_text() {
                Some(v) => format!("{g}:{v}"),
                None => g.to_string(),
            });
        }
        if let Some(p) = pom.packaging.as_ref().filter(|p| *p != "jar") {
            note.push(p.clone());
        }
        let root = rel == ".";
        let mut actions = Vec::new();
        if root {
            actions.push(run("reload", "Reload project".into()));
            actions.push(run("download", "Download dependencies".into()));
            let profiles: Vec<Node> = pom
                .profiles
                .iter()
                .filter(|p| !p.id.is_empty())
                .map(|p| Node {
                    id: format!("profile:{}", p.id),
                    label: p.id.clone(),
                    note: if p.active_by_default {
                        "active by default".into()
                    } else {
                        String::new()
                    },
                    icon: Some(Icon::Options),
                    check: Some(Check {
                        on: self.profile_on(choices, &p.id),
                        can_toggle: true,
                    }),
                    ..Node::default()
                })
                .collect();
            children.extend(group("profiles".into(), "Profiles", profiles, true));
        }
        Node {
            id: format!("module:{rel}"),
            label: pom.artifact_id().to_string(),
            note: note.join(" · "),
            icon: Some(Icon::Unit),
            tip: Some(match (&m.profile, root) {
                (_, true) => format!("{} · {}", m.dir.display(), self.program(choices).program),
                (Some(p), false) => format!("{} (profile {p})", m.dir.display()),
                (None, false) => m.dir.display().to_string(),
            }),
            file: Some(m.dir.join("pom.xml")),
            actions,
            children,
            ..Node::default()
        }
    }
}

/// A `command` row of `program <args>` in `dir`.
pub fn maven_row(name: &str, program: &str, args: &[String], dir: &Path) -> Value {
    json!({
        "name": name,
        "type": "command",
        "program": program,
        "args": args,
        "workingDir": dir.display().to_string(),
    })
}

fn run(id: &'static str, label: String) -> Action {
    Action {
        id: Cow::Borrowed(id),
        kind: ActionKind::Run,
        label,
    }
}

fn group(id: String, label: &str, children: Vec<Node>, counted: bool) -> Option<Node> {
    (!children.is_empty()).then(|| Node {
        id,
        label: label.into(),
        note: if counted {
            children.len().to_string()
        } else {
            String::new()
        },
        icon: Some(Icon::Group),
        children,
        ..Node::default()
    })
}

/// A setting's value as one text: a string, or a list's first.
fn first_text(value: Option<Value>) -> Option<String> {
    match value? {
        Value::String(s) => Some(s),
        Value::Array(list) => list
            .into_iter()
            .find_map(|v| v.as_str().map(str::to_string)),
        _ => None,
    }
}

impl Project for MavenProject {
    fn root(&self) -> &Path {
        &self.root
    }

    fn covers(&self, manifest: &Path) -> bool {
        let same = |a: &Path, b: &Path| {
            a == b
                || matches!(
                    (std::fs::canonicalize(a), std::fs::canonicalize(b)),
                    (Ok(x), Ok(y)) if x == y
                )
        };
        self.modules
            .iter()
            .any(|m| same(manifest, &m.dir.join("pom.xml")))
    }

    fn output_dir(&self) -> Option<PathBuf> {
        Some(self.root.join("target"))
    }

    fn tree(&self, choices: &Choices) -> Vec<Node> {
        vec![self.module_node(&self.modules[0], choices)]
    }

    /// The profiles chosen before (`saved`), and Fleet's `maven.home` and
    /// `maven.user.settings` ("Additional maven homes", "Additional maven
    /// user settings files": a list, of which the first is taken, or one
    /// text).
    fn choices(&self, setting: &dyn Fn(&str) -> Option<Value>, saved: Option<&Value>) -> Choices {
        let mut out = Map::new();
        if let Some(p) = saved
            .and_then(|s| s.get("profiles"))
            .filter(|p| p.is_object())
        {
            out.insert("profiles".into(), p.clone());
        }
        if let Some(h) = first_text(setting("maven.home")) {
            out.insert("home".into(), h.into());
        }
        if let Some(s) = first_text(setting("maven.user.settings")) {
            out.insert("userSettings".into(), s.into());
        }
        let mut choices = Value::Object(out);
        self.retain(&mut choices);
        choices
    }

    fn retain(&self, choices: &mut Choices) {
        let ids: Vec<&str> = self.modules[0]
            .pom
            .profiles
            .iter()
            .map(|p| p.id.as_str())
            .collect();
        if let Some(Value::Object(p)) = choices.get_mut("profiles") {
            p.retain(|k, _| ids.contains(&k.as_str()));
        }
    }

    fn toggle(&self, choices: &mut Choices, node: &str) -> Result<(), String> {
        let id = node
            .strip_prefix("profile:")
            .ok_or("Nothing to choose here")?;
        if !self.modules[0].pom.profiles.iter().any(|p| p.id == id) {
            return Err(format!("No profile {id}"));
        }
        let on = self.profile_on(choices, id);
        if !choices.is_object() {
            *choices = Value::Object(Map::new());
        }
        let map = choices.as_object_mut().expect("an object");
        let profiles = map
            .entry("profiles")
            .or_insert_with(|| Value::Object(Map::new()));
        if !profiles.is_object() {
            *profiles = Value::Object(Map::new());
        }
        profiles
            .as_object_mut()
            .expect("an object")
            .insert(id.to_string(), Value::Bool(!on));
        Ok(())
    }

    fn launch(&self, choices: &Choices, node: &str, action: &str) -> Option<Launch> {
        let launch = |row: Value| Some(Launch { row, debug: false });
        if node == "module:." {
            let (name, goal) = match action {
                "reload" => ("Reload project", "validate"),
                "download" => ("Download dependencies", "dependency:go-offline"),
                _ => return None,
            };
            let name = format!("{name} ({})", self.modules[0].pom.artifact_id());
            return launch(self.row(choices, name, ".", &[goal]));
        }
        let (kind, rest) = node.split_once(':')?;
        match (kind, action) {
            ("phase", "run") => {
                let (rel, phase) = rest.rsplit_once(':')?;
                let m = self.module(rel)?;
                let name = format!("mvn {phase} ({})", m.pom.artifact_id());
                launch(self.row(choices, name, rel, &[phase]))
            }
            ("goal", "run") => {
                let (rel, rest) = rest.split_once(':')?;
                let (key, goal) = rest.rsplit_once(':')?;
                let m = self.module(rel)?;
                let c = m
                    .pom
                    .coordinates
                    .iter()
                    .find(|c| c.place == Place::Plugin && c.key().as_deref() == Some(key))?;
                let call = c.prefix().unwrap_or_else(|| match &c.version {
                    Some(v) => format!("{key}:{}", v.text),
                    None => key.to_string(),
                });
                let target = format!("{call}:{goal}");
                let name = format!("mvn {target} ({})", m.pom.artifact_id());
                launch(self.row(choices, name, rel, &[&target]))
            }
            _ => None,
        }
    }

    fn reads_again_after(&self, node: &str, action: &str) -> bool {
        node == "module:." && matches!(action, "reload" | "download")
    }

    fn notes(&self, choices: &Choices) -> Vec<String> {
        let mut out: Vec<String> = self
            .missing
            .iter()
            .map(|m| format!("The module {m} holds no pom.xml"))
            .collect();
        if let How::WrapperDownloads(url) = self.program(choices).how {
            let from = program::host(&url).unwrap_or("its distributionUrl");
            let own = crate::central::is_central_url(
                url.split("/org/apache/maven/").next().unwrap_or(""),
            );
            out.push(if own {
                format!("mvnw downloads Maven from {from} on the first click")
            } else {
                format!("mvnw downloads Maven from {from} (not Maven Central) on the first click")
            });
        }
        out
    }
}

#[cfg(test)]
mod tests;
