//! A CMake project as the build tool's tool shows it
//! (`weep_cargo::build::Project`): the project, its configure and build
//! presets as check boxes (one of each chosen), its targets by kind with
//! what each starts, and CTest's tests once the folder has them. Read from
//! files alone: the presets, and the build folder's reply where CMake
//! left one (`api`). Before the first configure the tree is the project
//! and its presets, and the project's Configure; nothing runs until the
//! user starts something (rule 4 of admission).
//!
//! What a node starts is a `weep.cmake` or `weep.ctest` row
//! (`crate::rows`), run through the launcher like any other.

use crate::api::{Reply, Target, TargetKind};
use crate::folder::{self, BuildDir};
use crate::presets::Presets;
use crate::rows;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use weep_cargo::build::{
    Action, ActionKind, Check, Choices, Icon, Launch, Loaded, Node, Preset, Project, Words,
};

/// What the tool says for CMake (WEEP's own words, estimates).
pub const WORDS: Words = Words {
    name: "CMake",
    icon: "weep/cmake",
    glyph: "△",
    units: "Projects",
    options: "Presets",
    empty: "Open a folder with a CMakeLists.txt to see its targets",
    failed: "The CMake project was not read",
    loading: "Reading the CMake project…",
    refused: "Not changed",
};

/// The targets a Visual Studio or Xcode build folder adds of its own,
/// which run nothing of the project's.
const GENERATORS_OWN: [&str; 6] = [
    "ALL_BUILD",
    "ZERO_CHECK",
    "INSTALL",
    "RUN_TESTS",
    "PACKAGE",
    "ALL_CHECK",
];

/// A configure preset and its build folder's reply, where it has one.
#[derive(Debug)]
struct Configured {
    /// The configure preset; `None` for a project without presets.
    preset: Option<String>,
    dir: BuildDir,
    reply: Option<Reply>,
    /// CTest's file is in the folder (`enable_testing()` ran).
    ctest: bool,
}

/// What [`load`] read.
#[derive(Debug)]
pub struct CMakeProject {
    root: PathBuf,
    /// `project()`'s name in the top `CMakeLists.txt`, else the folder's.
    name: String,
    /// The visible configure presets' names, in the files' order, with
    /// their display names.
    configure: Vec<(String, String)>,
    /// The visible build presets' names with their configure presets.
    build: Vec<(String, Option<String>)>,
    /// One per visible configure preset, or one for the project.
    folders: Vec<Configured>,
}

/// The project in the folder `dir` (that of a `CMakeLists.txt`). Reads
/// files; starts nothing.
pub fn load(dir: &Path) -> Loaded {
    let text = std::fs::read_to_string(dir.join(folder::MANIFEST))
        .map_err(|e| format!("{}: {e}", dir.join(folder::MANIFEST).display()))?;
    let presets = Presets::read(dir)?;
    let configure: Vec<(String, String)> = presets
        .visible_configure(dir)
        .iter()
        .map(|p| (p.name.clone(), presets.display_name_of(&p.name)))
        .collect();
    let build = presets
        .visible_build(dir)
        .into_iter()
        .map(|(b, c)| (b.name.clone(), c))
        .collect();
    let read = |preset: Option<&str>| {
        let dir = folder::decide(dir, &presets, preset);
        let reply = Reply::read(&dir.path).ok();
        let ctest = dir.path.join("CTestTestfile.cmake").is_file();
        Configured {
            preset: dir.preset().map(str::to_string),
            dir,
            reply,
            ctest,
        }
    };
    let folders = if configure.is_empty() {
        vec![read(None)]
    } else {
        configure.iter().map(|(name, _)| read(Some(name))).collect()
    };
    Ok(Arc::new(CMakeProject {
        root: dir.to_path_buf(),
        name: project_name(&text).unwrap_or_else(|| {
            dir.file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| "CMake".into())
        }),
        configure,
        build,
        folders,
    }))
}

/// The first `project(<name>` of a `CMakeLists.txt`'s text.
pub fn project_name(text: &str) -> Option<String> {
    crate::places::commands(text)
        .into_iter()
        .find(|c| c.name.eq_ignore_ascii_case("project"))
        .and_then(|c| c.args.first().map(|a| a.text.clone()))
        .filter(|n| !n.is_empty() && !n.contains("${"))
}

/// The chosen configure and build presets in `choices`.
fn chosen(choices: &Choices) -> (Option<&str>, Option<&str>) {
    let get = |key: &str| choices.get(key).and_then(Value::as_str);
    (get("preset"), get("buildPreset"))
}

/// Strings leaked once a process (the tool's presets are `'static`).
fn interned(text: &str) -> &'static str {
    static SEEN: Mutex<Vec<&'static str>> = Mutex::new(Vec::new());
    let mut seen = SEEN.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(s) = seen.iter().find(|s| **s == text) {
        return s;
    }
    let s: &'static str = Box::leak(text.to_string().into_boxed_str());
    seen.push(s);
    s
}

fn action(id: &'static str, kind: ActionKind, label: String) -> Action {
    Action { id, kind, label }
}

impl CMakeProject {
    /// The configure preset in force: the chosen one where it is visible,
    /// else the first.
    fn preset<'a>(&'a self, choices: &'a Choices) -> Option<&'a str> {
        let (configure, _) = chosen(choices);
        configure
            .filter(|c| self.configure.iter().any(|(n, _)| n == c))
            .or_else(|| self.configure.first().map(|(n, _)| n.as_str()))
    }

    /// The build preset in force: the chosen one where it builds the
    /// configure preset in force.
    fn build_preset<'a>(&'a self, choices: &'a Choices) -> Option<&'a str> {
        let (_, build) = chosen(choices);
        let preset = self.preset(choices);
        build.filter(|b| {
            self.build
                .iter()
                .any(|(n, c)| n == b && c.as_deref() == preset)
        })
    }

    fn folder(&self, choices: &Choices) -> &Configured {
        let preset = self.preset(choices);
        self.folders
            .iter()
            .find(|f| f.preset.as_deref() == preset)
            .unwrap_or(&self.folders[0])
    }

    /// A row of this project, with the presets chosen.
    fn row(&self, choices: &Choices, kind: &str, name: String, fields: Value) -> Value {
        let mut row = json!({
            "type": kind,
            "name": name,
            "project": self.root.display().to_string(),
        });
        if let Some(p) = self.preset(choices) {
            row["preset"] = json!(p);
        }
        if let Some(b) = self.build_preset(choices) {
            row["buildPreset"] = json!(b);
        }
        if let (Some(row), Some(fields)) = (row.as_object_mut(), fields.as_object()) {
            for (k, v) in fields {
                row.insert(k.clone(), v.clone());
            }
        }
        row
    }

    fn target_node(&self, t: &Target) -> Node {
        let executable = t.kind == TargetKind::Executable;
        let test = executable && t.framework().is_some();
        let icon = match &t.kind {
            TargetKind::Executable if test => Icon::Test,
            TargetKind::Executable => Icon::Program,
            k if k.is_library() => Icon::Library,
            _ => Icon::BuildStep,
        };
        let mut actions = Vec::new();
        if executable {
            actions.push(action("run", ActionKind::Run, format!("Run '{}'", t.name)));
            actions.push(action(
                "debug",
                ActionKind::Debug,
                format!("Debug '{}'", t.name),
            ));
        }
        actions.push(action(
            "build",
            ActionKind::Run,
            format!("Build '{}'", t.name),
        ));
        let note = match &t.kind {
            TargetKind::Executable => "executable",
            TargetKind::StaticLibrary => "static library",
            TargetKind::SharedLibrary => "shared library",
            TargetKind::ModuleLibrary => "module library",
            TargetKind::ObjectLibrary => "object library",
            TargetKind::InterfaceLibrary => "interface library",
            TargetKind::Utility => "custom target",
            TargetKind::Other(_) => "",
        };
        Node {
            id: format!("target:{}", t.name),
            label: t.name.clone(),
            note: note.to_string(),
            icon: Some(icon),
            tip: t.artifacts.first().map(|a| a.display().to_string()),
            file: t.defined_at.as_ref().map(|(f, _)| f.clone()),
            actions,
            ..Node::default()
        }
    }

    fn presets_node(&self, choices: &Choices) -> Option<Node> {
        if self.configure.is_empty() {
            return None;
        }
        let preset = self.preset(choices);
        Some(Node {
            id: "presets".into(),
            label: "Configure Presets".into(),
            icon: Some(Icon::Options),
            children: self
                .configure
                .iter()
                .map(|(name, display)| Node {
                    id: format!("preset:{name}"),
                    label: name.clone(),
                    note: if display != name {
                        display.clone()
                    } else {
                        String::new()
                    },
                    icon: Some(Icon::Options),
                    check: Some(Check {
                        on: Some(name.as_str()) == preset,
                        can_toggle: true,
                    }),
                    ..Node::default()
                })
                .collect(),
            ..Node::default()
        })
    }

    fn build_presets_node(&self, choices: &Choices) -> Option<Node> {
        let preset = self.preset(choices);
        let mine: Vec<&String> = self
            .build
            .iter()
            .filter(|(_, c)| c.as_deref() == preset)
            .map(|(n, _)| n)
            .collect();
        if mine.is_empty() {
            return None;
        }
        let build = self.build_preset(choices);
        Some(Node {
            id: "build-presets".into(),
            label: "Build Presets".into(),
            icon: Some(Icon::Options),
            children: mine
                .into_iter()
                .map(|name| Node {
                    id: format!("build-preset:{name}"),
                    label: name.clone(),
                    icon: Some(Icon::Options),
                    check: Some(Check {
                        on: Some(name.as_str()) == build,
                        can_toggle: true,
                    }),
                    ..Node::default()
                })
                .collect(),
            ..Node::default()
        })
    }
}

/// Where a target's row goes in the tree: programs, tests, libraries, the
/// rest; by name within each.
fn order(t: &Target) -> (u8, String) {
    let rank = match &t.kind {
        TargetKind::Executable if t.framework().is_none() => 0,
        TargetKind::Executable => 1,
        k if k.is_library() => 2,
        _ => 3,
    };
    (rank, t.name.to_lowercase())
}

impl Project for CMakeProject {
    fn root(&self) -> &Path {
        &self.root
    }

    /// Every `CMakeLists.txt` below the top one is the same project's
    /// (`add_subdirectory`), read through the top one's build.
    fn covers(&self, manifest: &Path) -> bool {
        manifest.starts_with(&self.root)
    }

    fn output_dir(&self) -> Option<PathBuf> {
        Some(self.folders[0].dir.path.clone())
    }

    fn tree(&self, choices: &Choices) -> Vec<Node> {
        let folder = self.folder(choices);
        let build_dir = folder
            .dir
            .path
            .strip_prefix(&self.root)
            .map(|p| p.display().to_string())
            .unwrap_or_else(|_| folder.dir.path.display().to_string());
        let mut children = Vec::new();
        children.extend(self.presets_node(choices));
        children.extend(self.build_presets_node(choices));
        let note = match &folder.reply {
            Some(_) => build_dir,
            None => format!("{build_dir}, not configured yet"),
        };
        let mut actions = vec![action(
            "configure",
            ActionKind::Run,
            format!("Configure '{}'", self.name),
        )];
        if let Some(reply) = &folder.reply {
            actions.insert(
                0,
                action("build", ActionKind::Run, format!("Build '{}'", self.name)),
            );
            let config = reply.config(None);
            let mut targets: Vec<&Target> = config
                .map(|c| c.targets.iter().collect())
                .unwrap_or_default();
            targets.retain(|t| !GENERATORS_OWN.contains(&t.name.as_str()));
            targets.sort_by_key(|t| order(t));
            children.extend(targets.into_iter().map(|t| self.target_node(t)));
            if folder.ctest {
                actions.push(action("ctest", ActionKind::Run, "Run CTest".into()));
                children.push(Node {
                    id: "ctest".into(),
                    label: "CTest".into(),
                    note: "every test".into(),
                    icon: Some(Icon::Test),
                    actions: vec![action("ctest", ActionKind::Run, "Run CTest".into())],
                    ..Node::default()
                });
            }
        }
        vec![Node {
            id: "project".into(),
            label: self.name.clone(),
            note,
            icon: Some(Icon::Unit),
            tip: Some(folder.dir.path.display().to_string()),
            file: Some(self.root.join(folder::MANIFEST)),
            actions,
            children,
            ..Node::default()
        }]
    }

    fn choices(&self, _setting: &dyn Fn(&str) -> Option<Value>, saved: Option<&Value>) -> Choices {
        let mut choices = saved.cloned().unwrap_or(Value::Null);
        self.retain(&mut choices);
        choices
    }

    fn retain(&self, choices: &mut Choices) {
        let (configure, build) = chosen(choices);
        let keep_configure = configure.is_some_and(|c| self.configure.iter().any(|(n, _)| n == c));
        let keep_build = build.is_some_and(|b| self.build.iter().any(|(n, _)| n == b));
        let mut kept = serde_json::Map::new();
        if keep_configure {
            kept.insert("preset".into(), json!(configure));
        }
        if keep_build {
            kept.insert("buildPreset".into(), json!(build));
        }
        *choices = if kept.is_empty() {
            Value::Null
        } else {
            Value::Object(kept)
        };
    }

    fn toggle(&self, choices: &mut Choices, node: &str) -> Result<(), String> {
        if let Some(name) = node.strip_prefix("preset:") {
            if !self.configure.iter().any(|(n, _)| n == name) {
                return Err(format!("No configure preset '{name}'"));
            }
            let mut map = serde_json::Map::new();
            map.insert("preset".into(), json!(name));
            *choices = Value::Object(map);
            return Ok(());
        }
        if let Some(name) = node.strip_prefix("build-preset:") {
            let Some((_, configure)) = self.build.iter().find(|(n, _)| n == name) else {
                return Err(format!("No build preset '{name}'"));
            };
            let mut map = serde_json::Map::new();
            if let Some(c) = configure {
                map.insert("preset".into(), json!(c));
            }
            // A second click on the chosen one leaves the build to the
            // configure preset alone.
            if self.build_preset(choices) != Some(name) {
                map.insert("buildPreset".into(), json!(name));
            }
            *choices = Value::Object(map);
            return Ok(());
        }
        Err("Only a preset is chosen here".into())
    }

    fn presets(&self) -> &'static [Preset] {
        let list: Vec<Preset> = self
            .configure
            .iter()
            .map(|(name, display)| Preset {
                id: interned(&format!("preset:{name}")),
                label: interned(display),
            })
            .collect();
        if list.is_empty() {
            return &[];
        }
        // One slice a set of names, kept for the process.
        static SLICES: Mutex<Vec<&'static [Preset]>> = Mutex::new(Vec::new());
        let mut slices = SLICES.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(s) = slices.iter().find(|s| **s == list.as_slice()) {
            return s;
        }
        let s: &'static [Preset] = Box::leak(list.into_boxed_slice());
        slices.push(s);
        s
    }

    fn preset(&self, choices: &mut Choices, id: &str) {
        let _ = self.toggle(choices, id);
    }

    fn launch(&self, choices: &Choices, node: &str, action: &str) -> Option<Launch> {
        let row = |kind: &str, name: String, fields: Value| self.row(choices, kind, name, fields);
        let launch = |row: Value, debug: bool| Some(Launch { row, debug });
        match (node, action) {
            ("project", "configure") => launch(
                row(
                    rows::CMAKE,
                    format!("Configure {}", self.name),
                    json!({"action": "configure"}),
                ),
                false,
            ),
            ("project", "build") => launch(
                row(
                    rows::CMAKE,
                    format!("Build {}", self.name),
                    json!({"action": "build"}),
                ),
                false,
            ),
            ("project" | "ctest", "ctest") => launch(
                row(rows::CTEST, format!("CTest {}", self.name), json!({})),
                false,
            ),
            _ => {
                let name = node.strip_prefix("target:")?;
                let folder = self.folder(choices);
                let target = folder.reply.as_ref()?.config(None)?.target(name)?;
                let executable = target.kind == TargetKind::Executable;
                match action {
                    "build" => launch(
                        row(
                            rows::CMAKE,
                            format!("Build {name}"),
                            json!({"action": "build", "target": name}),
                        ),
                        false,
                    ),
                    "run" | "debug" if executable => launch(
                        row(rows::CMAKE, name.to_string(), json!({"target": name})),
                        true,
                    ),
                    _ => None,
                }
            }
        }
    }

    fn notes(&self, choices: &Choices) -> Vec<String> {
        let folder = self.folder(choices);
        match (&folder.reply, &folder.dir.origin) {
            (Some(_), _) => Vec::new(),
            (None, folder::Origin::Own) => vec![format!(
                "Configure reads the targets; it builds in {} (WEEP's own folder)",
                folder.dir.path.display()
            )],
            (None, _) => vec![format!(
                "Configure reads the targets of {}",
                folder.dir.path.display()
            )],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_project_is_named_by_its_project_command() {
        assert_eq!(
            project_name("cmake_minimum_required(VERSION 3.20)\nproject(demo C CXX)\n").as_deref(),
            Some("demo")
        );
        assert_eq!(
            project_name("# project(no)\nPROJECT( Big VERSION 1.0)").as_deref(),
            Some("Big")
        );
        assert_eq!(project_name("project(${NAME})"), None);
        assert_eq!(project_name("add_executable(x a.c)"), None);
    }

    #[test]
    fn before_a_configure_the_tree_is_the_project_and_its_presets() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        std::fs::write(
            root.join("CMakeLists.txt"),
            "project(demo)\nadd_executable(hello main.c)\n",
        )
        .unwrap();
        std::fs::write(
            root.join("CMakePresets.json"),
            r#"{"version": 3,
               "configurePresets": [{"name": "dev", "displayName": "Developer", "binaryDir": "out/dev"},
                                    {"name": "rel", "binaryDir": "out/rel"}],
               "buildPresets": [{"name": "dev-all", "configurePreset": "dev"}]}"#,
        )
        .unwrap();
        let project = load(root).unwrap();
        assert!(project.covers(&root.join("src/CMakeLists.txt")));
        assert!(!project.covers(Path::new("/elsewhere/CMakeLists.txt")));
        let none = Value::Null;
        let tree = project.tree(&none);
        assert_eq!(tree.len(), 1);
        let top = &tree[0];
        assert_eq!(top.label, "demo");
        assert_eq!(top.note, "out/dev, not configured yet");
        let actions: Vec<&str> = top.actions.iter().map(|a| a.id).collect();
        assert_eq!(actions, ["configure"]);
        let rows: Vec<(&str, Option<bool>)> = top.children[0]
            .children
            .iter()
            .map(|n| (n.label.as_str(), n.check.map(|c| c.on)))
            .collect();
        assert_eq!(rows, [("dev", Some(true)), ("rel", Some(false))]);
        assert_eq!(top.children[0].children[0].note, "Developer");
        assert_eq!(top.children[1].label, "Build Presets");
        // Choosing `rel` moves the folder; its build presets are none.
        let mut choices = none.clone();
        project.toggle(&mut choices, "preset:rel").unwrap();
        assert_eq!(choices, json!({"preset": "rel"}));
        let tree = project.tree(&choices);
        assert_eq!(tree[0].note, "out/rel, not configured yet");
        assert_eq!(tree[0].children.len(), 1);
        assert!(project.toggle(&mut choices, "preset:gone").is_err());
        assert!(project.toggle(&mut choices, "target:x").is_err());
        // A build preset brings its configure preset; a second click
        // takes it off again.
        project
            .toggle(&mut choices, "build-preset:dev-all")
            .unwrap();
        assert_eq!(choices, json!({"preset": "dev", "buildPreset": "dev-all"}));
        project
            .toggle(&mut choices, "build-preset:dev-all")
            .unwrap();
        assert_eq!(choices, json!({"preset": "dev"}));
        // The project's Configure, with the preset chosen.
        let configure = project.launch(&choices, "project", "configure").unwrap();
        assert_eq!(configure.row["type"], "weep.cmake");
        assert_eq!(configure.row["action"], "configure");
        assert_eq!(configure.row["preset"], "dev");
        assert_eq!(configure.row["project"], root.display().to_string());
        assert!(!configure.debug);
        assert!(
            project.launch(&choices, "target:hello", "run").is_none(),
            "no targets known yet"
        );
        // The ⋯ menu's presets are the same choice.
        let presets = project.presets();
        assert_eq!(presets.len(), 2);
        assert_eq!(
            (presets[0].id, presets[0].label),
            ("preset:dev", "Developer")
        );
        let mut again = Value::Null;
        project.preset(&mut again, "preset:rel");
        assert_eq!(again, json!({"preset": "rel"}));
        // Saved choices of presets since gone are dropped.
        let mut stale = json!({"preset": "old", "buildPreset": "dev-all"});
        project.retain(&mut stale);
        assert_eq!(stale, json!({"buildPreset": "dev-all"}));
        assert!(!project.notes(&none).is_empty());
    }

    #[test]
    fn without_presets_the_folder_is_weeps_own() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        std::fs::write(
            root.join("CMakeLists.txt"),
            "add_executable(hello main.c)\n",
        )
        .unwrap();
        let project = load(root).unwrap();
        let tree = project.tree(&Value::Null);
        assert_eq!(tree[0].label, root.file_name().unwrap().to_string_lossy());
        assert_eq!(tree[0].note, "build, not configured yet");
        assert!(tree[0].children.is_empty());
        assert!(project.presets().is_empty());
        assert_eq!(project.output_dir(), Some(root.join("build")));
        let notes = project.notes(&Value::Null);
        assert!(notes[0].contains("WEEP's own folder"), "{notes:?}");
        assert!(load(&root.join("missing")).is_err());
    }
}
