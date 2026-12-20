//! A folder's `pyproject.toml` or `requirements.txt` as a project of the
//! build tool's tool (`weep_cargo::build::Project`): the package with its
//! entry points, its install, its optional dependencies and dependency
//! groups as check boxes, its requirements files, and a uv workspace's
//! members nested below it, each with its own.
//!
//! Reading starts no process: the files are read as they are, with the
//! `toml` crate (a file TOML refuses is the tool's error, with its line).
//! What is read:
//!
//! - `[project]`: `name`, `version` (or "dynamic"), `scripts` and
//!   `gui-scripts` (PEP 621's entry points, `name = "module:attr"`),
//!   `optional-dependencies` (the extras).
//! - `[dependency-groups]` (PEP 735), and uv's `[tool.uv]`
//!   `default-groups` (uv's own default being `dev`) and
//!   `[tool.uv.workspace]` `members` and `exclude`.
//! - The requirements files of the package's folder: `requirements.txt`,
//!   `requirements-*.txt` and `requirements_*.txt`, and the `.txt` files
//!   of a `requirements/` folder beside it. Only `requirements.txt` and
//!   `pyproject.toml` are manifests (the language row's `manifests`):
//!   the others belong to the project of their folder.
//!
//! What a node starts goes through the Python toolchain: a script is a
//! `python` row (Fleet's type) running the console script the project's
//! install put into the workspace's environment, so it runs, and is
//! debugged, under the chosen interpreter as typing its name in that
//! environment would. The install (`uv sync` where the project uses uv,
//! else `python -m pip install -e .`) and a requirements file's install
//! (`python -m pip install -r`, or `uv pip install -r` in an environment
//! without pip) reach the network: they run only when the user clicks
//! them, never by themselves.

use serde_json::{json, Value};
use std::borrow::Cow;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use toml::Table;
use weep_cargo::build::{
    Action, ActionKind, Check, Choices, Icon, Launch, Loaded, Node, Preset, Project, Words,
};

/// The project's own file.
pub const MANIFEST: &str = "pyproject.toml";
/// The requirements file that is a manifest of its own (a folder of
/// requirements alone).
pub const REQUIREMENTS: &str = "requirements.txt";

/// No more uv workspace members than this are read (an estimate, as
/// npm's).
const MEMBER_LIMIT: usize = 200;
/// How deep a `**` in a member pattern looks.
const GLOB_DEPTH: usize = 6;

/// What the tool says for Python's projects. WEEP's own words
/// (estimates).
pub const WORDS: Words = Words {
    name: Cow::Borrowed("Python"),
    icon: Cow::Borrowed("weep/file-python"),
    // In the bundled JetBrains Mono (its `cmap`), beside CMake's.
    glyph: Cow::Borrowed("▽"),
    units: Cow::Borrowed("Projects"),
    options: Cow::Borrowed("Dependencies"),
    empty: Cow::Borrowed("Open a folder with a pyproject.toml to see its project"),
    failed: Cow::Borrowed("pyproject.toml was not read"),
    loading: Cow::Borrowed("Reading pyproject.toml…"),
    refused: Cow::Borrowed("Not changed"),
};

/// The folder names under which no manifest is the workspace's own: an
/// environment's, a tool's cache.
const NOT_OURS: [&str; 9] = [
    ".venv",
    "venv",
    "site-packages",
    "dist-packages",
    ".tox",
    ".nox",
    "__pypackages__",
    "node_modules",
    ".git",
];

/// An entry point of `[project.scripts]` or `[project.gui-scripts]`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Script {
    pub name: String,
    /// `module:attr` as written (an extras' `[...]` suffix dropped).
    pub entry: String,
    pub gui: bool,
}

impl Script {
    /// The module and the attribute (`None`: the module alone).
    pub fn target(&self) -> (&str, Option<&str>) {
        match self.entry.split_once(':') {
            Some((module, attr)) => (module.trim(), Some(attr.trim()).filter(|a| !a.is_empty())),
            None => (self.entry.trim(), None),
        }
    }
}

/// One package: a folder with a `pyproject.toml`, or with requirements
/// files alone.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Package {
    pub dir: PathBuf,
    pub name: String,
    /// `[project]`'s version, `dynamic` where the build sets it, else empty.
    pub version: String,
    /// Whether the folder has a `pyproject.toml`.
    pub pyproject: bool,
    /// Whether it has a `[project]` table: something pip or uv installs.
    pub installable: bool,
    pub scripts: Vec<Script>,
    /// The extras, each with how many requirements it adds.
    pub extras: Vec<(String, usize)>,
    /// The dependency groups, each with how many requirements it holds.
    pub groups: Vec<(String, usize)>,
    /// The groups uv syncs unless told otherwise (`dev`, or
    /// `[tool.uv] default-groups`); none where uv is not the installer.
    pub default_groups: Vec<String>,
    /// Requirements files, relative to `dir` (`/`-separated), each with how
    /// many requirements it lists.
    pub requirements: Vec<(String, usize)>,
}

impl Package {
    /// The file the package was read from.
    pub fn file(&self) -> PathBuf {
        self.dir.join(if self.pyproject {
            MANIFEST
        } else {
            REQUIREMENTS
        })
    }

    fn folder_name(dir: &Path) -> String {
        dir.file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default()
    }

    /// Reads the package in `dir`: its `pyproject.toml`, else its
    /// requirements files. `uv`: whether its project uses uv, for the
    /// groups uv syncs by default.
    pub fn read(dir: &Path, uv: bool) -> Result<Package, String> {
        let file = dir.join(MANIFEST);
        let requirements = requirement_files(dir);
        if !file.is_file() {
            if !dir.join(REQUIREMENTS).is_file() {
                return Err(format!(
                    "{}: no {MANIFEST} or {REQUIREMENTS}",
                    dir.display()
                ));
            }
            return Ok(Package {
                dir: dir.to_path_buf(),
                name: Package::folder_name(dir),
                version: String::new(),
                pyproject: false,
                installable: false,
                scripts: Vec::new(),
                extras: Vec::new(),
                groups: Vec::new(),
                default_groups: Vec::new(),
                requirements,
            });
        }
        let text =
            std::fs::read_to_string(&file).map_err(|e| format!("{}: {e}", file.display()))?;
        let table = parse(&text).map_err(|e| format!("{}: {e}", file.display()))?;
        Ok(Package::of(dir, &table, uv, requirements))
    }

    /// The package of a parsed `pyproject.toml`.
    pub fn of(dir: &Path, table: &Table, uv: bool, requirements: Vec<(String, usize)>) -> Package {
        let project = table.get("project").and_then(toml::Value::as_table);
        let text = |key: &str| {
            project
                .and_then(|p| p.get(key))
                .and_then(toml::Value::as_str)
                .map(str::to_string)
        };
        let dynamic = project
            .and_then(|p| p.get("dynamic"))
            .and_then(toml::Value::as_array)
            .is_some_and(|d| d.iter().any(|v| v.as_str() == Some("version")));
        let version = text("version")
            .or_else(|| dynamic.then(|| "dynamic".to_string()))
            .unwrap_or_default();
        let mut scripts = Vec::new();
        for (key, gui) in [("scripts", false), ("gui-scripts", true)] {
            let Some(entries) = project.and_then(|p| p.get(key)).and_then(|v| v.as_table()) else {
                continue;
            };
            for (name, entry) in entries {
                let Some(entry) = entry.as_str() else {
                    continue;
                };
                // `module:attr [extra]`: the extras are pip's old form.
                let entry = entry.split('[').next().unwrap_or(entry).trim();
                if name.is_empty() || entry.is_empty() {
                    continue;
                }
                scripts.push(Script {
                    name: name.clone(),
                    entry: entry.to_string(),
                    gui,
                });
            }
        }
        let counted = |t: Option<&Table>| -> Vec<(String, usize)> {
            t.into_iter()
                .flatten()
                .map(|(name, list)| {
                    let n = list.as_array().map_or(0, Vec::len);
                    (name.clone(), n)
                })
                .collect()
        };
        let extras = counted(
            project
                .and_then(|p| p.get("optional-dependencies"))
                .and_then(toml::Value::as_table),
        );
        let groups = counted(
            table
                .get("dependency-groups")
                .and_then(toml::Value::as_table),
        );
        let tool_uv = table
            .get("tool")
            .and_then(|t| t.get("uv"))
            .and_then(toml::Value::as_table);
        let default_groups = if !uv {
            Vec::new()
        } else {
            match tool_uv.and_then(|t| t.get("default-groups")) {
                Some(toml::Value::Array(names)) => names
                    .iter()
                    .filter_map(|n| n.as_str().map(str::to_string))
                    .collect(),
                // `"all"`.
                Some(toml::Value::String(all)) if all == "all" => {
                    groups.iter().map(|(n, _)| n.clone()).collect()
                }
                _ => vec!["dev".to_string()],
            }
        };
        let default_groups = default_groups
            .into_iter()
            .filter(|g| groups.iter().any(|(n, _)| n == g))
            .collect();
        Package {
            dir: dir.to_path_buf(),
            name: text("name")
                .filter(|n| !n.is_empty())
                .unwrap_or_else(|| Package::folder_name(dir)),
            version,
            pyproject: true,
            installable: project.is_some(),
            scripts,
            extras,
            groups,
            default_groups,
            requirements,
        }
    }
}

/// A `pyproject.toml`'s text as a table, or TOML's words for what is
/// wrong (with its line).
pub fn parse(text: &str) -> Result<Table, String> {
    text.parse::<Table>()
        .map_err(|e| e.to_string().trim_end().to_string())
}

/// How many requirements a requirements file lists: its lines that are
/// neither empty, a comment nor an option (`-r`, `--index-url`).
pub fn count_requirements(text: &str) -> usize {
    text.lines()
        .map(|l| l.split(" #").next().unwrap_or(l).trim())
        .filter(|l| !l.is_empty() && !l.starts_with('#') && !l.starts_with('-'))
        .count()
}

/// The requirements files of a folder, relative to it: `requirements.txt`
/// first, then `requirements-*.txt` and `requirements_*.txt`, then the
/// `.txt` files of `requirements/`, each sorted by name.
pub fn requirement_files(dir: &Path) -> Vec<(String, usize)> {
    let txt_files = |dir: &Path| -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(dir)
            .into_iter()
            .flatten()
            .flatten()
            .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
            .filter_map(|e| e.file_name().into_string().ok())
            .filter(|n| n.ends_with(".txt"))
            .collect();
        names.sort();
        names
    };
    let own = txt_files(dir);
    let mut found: Vec<String> = Vec::new();
    if own.iter().any(|n| n == REQUIREMENTS) {
        found.push(REQUIREMENTS.to_string());
    }
    found.extend(
        own.into_iter()
            .filter(|n| n.starts_with("requirements-") || n.starts_with("requirements_")),
    );
    found.extend(
        txt_files(&dir.join("requirements"))
            .into_iter()
            .map(|n| format!("requirements/{n}")),
    );
    found
        .into_iter()
        .map(|rel| {
            let text = std::fs::read_to_string(dir.join(&rel)).unwrap_or_default();
            let n = count_requirements(&text);
            (rel, n)
        })
        .collect()
}

/// Who installs a project's dependencies.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Manager {
    /// uv (`uv sync`), and why: its lock file or its `[tool.uv]` table.
    Uv(&'static str),
    /// pip, through the workspace's interpreter.
    Pip,
}

impl Manager {
    /// uv where the project's root has `uv.lock` or `[tool.uv]`, else pip.
    pub fn of(root: &Path, table: Option<&Table>) -> Manager {
        if root.join("uv.lock").is_file() {
            Manager::Uv("uv.lock")
        } else if table
            .and_then(|t| t.get("tool"))
            .and_then(|t| t.get("uv"))
            .is_some()
        {
            Manager::Uv("[tool.uv]")
        } else {
            Manager::Pip
        }
    }
}

/// A folder's Python project: its package and a uv workspace's members.
#[derive(Clone, Debug)]
pub struct PyProject {
    package: Package,
    members: Vec<Package>,
    /// How many members were left unread for the limit.
    unread: usize,
    manager: Manager,
}

/// Reads the project of the `pyproject.toml` (else `requirements.txt`) in
/// `dir`.
pub fn load(dir: &Path) -> Loaded {
    Ok(Arc::new(PyProject::read(dir)?))
}

/// The chosen extras and groups of one package.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Chosen {
    pub extras: Vec<String>,
    pub groups: Vec<String>,
}

/// The key the choices are kept under: the app keeps one value per
/// workspace for the first project of each build tool, so the value says
/// whose it is.
const CHOICES_KEY: &str = "pyproject";

impl PyProject {
    pub fn read(dir: &Path) -> Result<PyProject, String> {
        let file = dir.join(MANIFEST);
        let table = match std::fs::read_to_string(&file) {
            Ok(text) => Some(parse(&text).map_err(|e| format!("{}: {e}", file.display()))?),
            Err(_) => None,
        };
        let manager = Manager::of(dir, table.as_ref());
        let uv = matches!(manager, Manager::Uv(_));
        let package = Package::read(dir, uv)?;
        let workspace = table
            .as_ref()
            .and_then(|t| t.get("tool"))
            .and_then(|t| t.get("uv"))
            .and_then(|t| t.get("workspace"));
        let patterns = |key: &str| -> Vec<String> {
            workspace
                .and_then(|w| w.get(key))
                .and_then(toml::Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(|v| v.as_str().map(str::to_string))
                .collect()
        };
        let mut dirs = member_dirs(dir, &patterns("members"), &patterns("exclude"));
        let unread = dirs.len().saturating_sub(MEMBER_LIMIT);
        dirs.truncate(MEMBER_LIMIT);
        // A member that does not read is left out: the root still shows.
        let members = dirs
            .iter()
            .filter_map(|d| Package::read(d, uv).ok())
            .filter(|p| p.pyproject)
            .collect();
        Ok(PyProject {
            package,
            members,
            unread,
            manager,
        })
    }

    pub fn package(&self) -> &Package {
        &self.package
    }

    pub fn members(&self) -> &[Package] {
        &self.members
    }

    pub fn manager(&self) -> &Manager {
        &self.manager
    }

    fn packages(&self) -> impl Iterator<Item = &Package> {
        std::iter::once(&self.package).chain(&self.members)
    }

    /// A package's folder within the project, `.` for the project's own.
    fn rel(&self, package: &Package) -> String {
        rel_of(&self.package.dir, &package.dir)
    }

    fn package_at(&self, rel: &str) -> Option<&Package> {
        self.packages().find(|p| self.rel(p) == rel)
    }

    /// What is chosen for the package at `rel`: what `choices` say, else
    /// its defaults (no extra, the groups uv syncs by default).
    pub fn chosen(&self, choices: &Choices, rel: &str) -> Chosen {
        let Some(package) = self.package_at(rel) else {
            return Chosen::default();
        };
        let names = |v: Option<&Value>| -> Vec<String> {
            v.and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(|n| n.as_str().map(str::to_string))
                .collect()
        };
        match choices.get(CHOICES_KEY).and_then(|c| c.get(rel)) {
            Some(own) => Chosen {
                extras: names(own.get("extras")),
                groups: names(own.get("groups")),
            },
            None => Chosen {
                extras: Vec::new(),
                groups: package.default_groups.clone(),
            },
        }
    }

    fn set_chosen(&self, choices: &mut Choices, rel: &str, chosen: Chosen) {
        if !choices.is_object() || !choices.get(CHOICES_KEY).is_some_and(Value::is_object) {
            *choices = json!({ CHOICES_KEY: {} });
        }
        choices[CHOICES_KEY][rel] = json!({"extras": chosen.extras, "groups": chosen.groups});
    }

    /// The install's program and arguments for the package at `rel`
    /// under `choices`, and what runs it (a `python` row's module, or a
    /// program of its own).
    pub fn install_line(&self, choices: &Choices, rel: &str) -> Option<InstallLine> {
        let package = self.package_at(rel)?;
        if !package.installable {
            return None;
        }
        let chosen = self.chosen(choices, rel);
        Some(match self.manager {
            Manager::Uv(_) => {
                let mut args = vec!["sync".to_string()];
                if rel != "." {
                    args.extend(["--package".to_string(), package.name.clone()]);
                }
                for extra in &chosen.extras {
                    args.extend(["--extra".to_string(), extra.clone()]);
                }
                if chosen.groups != package.default_groups {
                    args.push("--no-default-groups".into());
                    for group in &chosen.groups {
                        args.extend(["--group".to_string(), group.clone()]);
                    }
                }
                InstallLine::Program {
                    program: "uv".into(),
                    args,
                    dir: self.package.dir.clone(),
                }
            }
            Manager::Pip => {
                let mut target = ".".to_string();
                if !chosen.extras.is_empty() {
                    target = format!(".[{}]", chosen.extras.join(","));
                }
                let mut args = vec!["install".to_string(), "-e".to_string(), target];
                for group in &chosen.groups {
                    args.extend(["--group".to_string(), group.clone()]);
                }
                InstallLine::Pip {
                    args,
                    dir: package.dir.clone(),
                }
            }
        })
    }

    fn package_node(&self, package: &Package, choices: &Choices) -> Node {
        let rel = self.rel(package);
        let file = Some(package.file());
        let mut children: Vec<Node> = Vec::new();
        for script in &package.scripts {
            let note = match script.gui {
                true => format!("{} (GUI)", script.entry),
                false => script.entry.clone(),
            };
            children.push(Node {
                id: keyed("script", &rel, &script.name),
                label: script.name.clone(),
                note,
                icon: Some(Icon::Program),
                tip: Some(format!(
                    "Runs the entry point {} under the workspace's interpreter",
                    script.entry
                )),
                file: file.clone(),
                actions: vec![
                    Action {
                        id: "run".into(),
                        kind: ActionKind::Run,
                        label: format!("Run '{}'", script.name),
                    },
                    Action {
                        id: "debug".into(),
                        kind: ActionKind::Debug,
                        label: format!("Debug '{}'", script.name),
                    },
                ],
                ..Node::default()
            });
        }
        if let Some(line) = self.install_line(choices, &rel) {
            let shown = line.display();
            children.push(Node {
                id: format!("install:{rel}"),
                label: "Install".into(),
                note: shown.clone(),
                icon: Some(Icon::BuildStep),
                tip: Some(format!(
                    "{shown}: installs the project and what is chosen into the environment \
                     (reaches the network)"
                )),
                file: file.clone(),
                actions: vec![Action {
                    id: "run".into(),
                    kind: ActionKind::Run,
                    label: format!("Run '{shown}'"),
                }],
                ..Node::default()
            });
        }
        for (name, count) in &package.requirements {
            children.push(Node {
                id: keyed("requirements", &rel, name),
                label: name.clone(),
                note: packages_note(*count),
                icon: Some(Icon::BuildStep),
                tip: Some(format!(
                    "Installs what {name} lists into the environment (reaches the network)"
                )),
                file: Some(package.dir.join(name)),
                actions: vec![Action {
                    id: "run".into(),
                    kind: ActionKind::Run,
                    label: format!("Install '{name}'"),
                }],
                ..Node::default()
            });
        }
        let chosen = self.chosen(choices, &rel);
        let boxes = |kind: &str, list: &[(String, usize)], on: &[String]| -> Vec<Node> {
            list.iter()
                .map(|(name, count)| Node {
                    id: keyed(kind, &rel, name),
                    label: name.clone(),
                    note: packages_note(*count),
                    icon: None,
                    file: file.clone(),
                    check: Some(Check {
                        on: on.contains(name),
                        can_toggle: true,
                    }),
                    ..Node::default()
                })
                .collect()
        };
        if !package.extras.is_empty() {
            children.push(Node {
                id: format!("extras:{rel}"),
                label: "Optional dependencies".into(),
                note: chosen_note(chosen.extras.len(), package.extras.len()),
                icon: Some(Icon::Options),
                tip: Some("The extras the install adds".into()),
                file: file.clone(),
                children: boxes("extra", &package.extras, &chosen.extras),
                ..Node::default()
            });
        }
        if !package.groups.is_empty() {
            children.push(Node {
                id: format!("groups:{rel}"),
                label: "Dependency groups".into(),
                note: chosen_note(chosen.groups.len(), package.groups.len()),
                icon: Some(Icon::Options),
                tip: Some("The dependency groups the install adds".into()),
                file: file.clone(),
                children: boxes("group", &package.groups, &chosen.groups),
                ..Node::default()
            });
        }
        if rel == "." {
            children.extend(self.members.iter().map(|m| self.package_node(m, choices)));
        }
        Node {
            id: format!("package:{rel}"),
            label: package.name.clone(),
            note: package.version.clone(),
            icon: Some(Icon::Unit),
            tip: Some(if rel == "." {
                package.dir.display().to_string()
            } else {
                rel.clone()
            }),
            file,
            children,
            ..Node::default()
        }
    }

    /// The row a script's run or debug starts, in the package's folder:
    /// the environment's console script run by its interpreter; where the
    /// project is not installed there, the entry point called through
    /// `python -c`, which runs but is not debugged.
    fn script_launch(&self, package: &Package, script: &Script) -> Launch {
        let rel = self.rel(package);
        let name = match rel.as_str() {
            "." => script.name.clone(),
            _ => format!("{}: {}", package.name, script.name),
        };
        let dir = package.dir.to_string_lossy().into_owned();
        if let Some(console) = console_script(&package.dir, &script.name) {
            let row = weep_run::python::python_row(
                &name,
                Some(&console.to_string_lossy()),
                None,
                &[],
                &package.dir,
            );
            return Launch {
                row: serde_json::to_value(row).unwrap_or(Value::Null),
                debug: true,
            };
        }
        let (module, attr) = script.target();
        if attr.is_none() {
            let row = weep_run::python::python_row(&name, None, Some(module), &[], &package.dir);
            return Launch {
                row: serde_json::to_value(row).unwrap_or(Value::Null),
                debug: true,
            };
        }
        let mut row = json!({
            "name": name,
            "type": "command",
            "program": weep_run::python::PROGRAM,
            "args": ["-c", call_entry(&script.entry)],
            "workingDir": dir,
        });
        // A `src` layout's package is found where it is, as an install
        // would find it.
        let top = module.split('.').next().unwrap_or(module);
        let src = package.dir.join("src");
        if src.join(top).is_dir() || src.join(format!("{top}.py")).is_file() {
            row["environment"] = json!({
                weep_run::python::PYTHONPATH: weep_run::python::python_path(
                    &[src],
                    std::env::var_os(weep_run::python::PYTHONPATH).as_deref(),
                )
            });
        }
        Launch { row, debug: false }
    }

    fn requirements_launch(&self, package: &Package, file: &str) -> Launch {
        let rel = self.rel(package);
        let name = match rel.as_str() {
            "." => format!("Install {file}"),
            _ => format!("{}: Install {file}", package.name),
        };
        let line = requirements_line(&package.dir, file);
        Launch {
            row: line.row(&name),
            debug: false,
        }
    }
}

/// What an install runs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InstallLine {
    /// `python -m pip <args>` in `dir`, under the workspace's interpreter.
    Pip { args: Vec<String>, dir: PathBuf },
    /// A program of its own (`uv`) in `dir`, its environment's folder
    /// first on `PATH`.
    Program {
        program: String,
        args: Vec<String>,
        dir: PathBuf,
    },
}

impl InstallLine {
    /// The line as the tool shows it.
    pub fn display(&self) -> String {
        match self {
            InstallLine::Pip { args, .. } => format!("pip {}", args.join(" ")),
            InstallLine::Program { program, args, .. } => {
                format!("{program} {}", args.join(" "))
            }
        }
    }

    /// The `run.json` row that runs it: a `python` row of pip's module,
    /// or a `command` row.
    pub fn row(&self, name: &str) -> Value {
        match self {
            InstallLine::Pip { args, dir } => {
                let row = weep_run::python::python_row(name, None, Some("pip"), args, dir);
                serde_json::to_value(row).unwrap_or(Value::Null)
            }
            InstallLine::Program { program, args, dir } => json!({
                "name": name,
                "type": "command",
                "program": program,
                "args": args,
                "workingDir": dir.to_string_lossy(),
            }),
        }
    }
}

/// How a requirements file is installed into the workspace's environment
/// in `dir`: pip where the environment has it, else uv's pip where uv is
/// on `PATH` (an environment uv made has no pip), else pip (which says
/// it is missing).
pub fn requirements_line(dir: &Path, file: &str) -> InstallLine {
    let args = vec!["install".to_string(), "-r".to_string(), file.to_string()];
    let toolchain = weep_toolchain::active_of(weep_toolchain::python::KIND.id, dir);
    let has_pip = toolchain.as_ref().is_none_or(|t| t.tool("pip").is_some());
    let uv = weep_toolchain::find_on("uv", std::env::var_os("PATH").as_deref());
    if !has_pip && uv.is_some() {
        let mut uv_args = vec!["pip".to_string()];
        uv_args.extend(args);
        return InstallLine::Program {
            program: "uv".into(),
            args: uv_args,
            dir: dir.to_path_buf(),
        };
    }
    InstallLine::Pip {
        args,
        dir: dir.to_path_buf(),
    }
}

/// The console script `name` in the environment of the workspace's
/// interpreter for `dir`, where the project's install put it.
pub fn console_script(dir: &Path, name: &str) -> Option<PathBuf> {
    let toolchain = weep_toolchain::active_of(weep_toolchain::python::KIND.id, dir)?;
    // A launcher on Windows is an `.exe` with the script zipped into it,
    // which Python runs as it runs a zip.
    toolchain.tool(name).map(Path::to_path_buf)
}

/// The `python -c` text that calls an entry point `module:attr` and
/// exits with what it returns, as a console script does.
pub fn call_entry(entry: &str) -> String {
    let (module, attr) = entry.split_once(':').unwrap_or((entry, ""));
    let module = module.trim();
    let attr = attr.trim();
    let first = attr.split('.').next().unwrap_or(attr);
    format!("import sys; from {module} import {first}; sys.exit({attr}())")
}

fn keyed(kind: &str, rel: &str, name: &str) -> String {
    format!("{kind}:{rel}\t{name}")
}

fn unkey<'a>(kind: &str, node: &'a str) -> Option<(&'a str, &'a str)> {
    node.strip_prefix(kind)?.strip_prefix(':')?.split_once('\t')
}

fn packages_note(n: usize) -> String {
    match n {
        1 => "1 package".into(),
        n => format!("{n} packages"),
    }
}

fn chosen_note(on: usize, of: usize) -> String {
    format!("{on} of {of}")
}

fn rel_of(root: &Path, dir: &Path) -> String {
    match dir.strip_prefix(root) {
        Ok(rel) if rel.as_os_str().is_empty() => ".".into(),
        Ok(rel) => rel
            .components()
            .map(|c| c.as_os_str().to_string_lossy().into_owned())
            .collect::<Vec<_>>()
            .join("/"),
        Err(_) => dir.display().to_string(),
    }
}

impl Project for PyProject {
    fn root(&self) -> &Path {
        &self.package.dir
    }

    fn covers(&self, manifest: &Path) -> bool {
        // Its own and its members' manifests, and whatever is installed or
        // cached below it (an environment's, a tool's).
        let not_ours = manifest.strip_prefix(&self.package.dir).is_ok_and(|rel| {
            rel.components()
                .any(|c| NOT_OURS.iter().any(|n| c.as_os_str() == *n))
        });
        not_ours
            || self
                .packages()
                .any(|p| manifest == p.dir.join(MANIFEST) || manifest == p.dir.join(REQUIREMENTS))
    }

    fn tree(&self, choices: &Choices) -> Vec<Node> {
        vec![self.package_node(&self.package, choices)]
    }

    fn choices(&self, _: &dyn Fn(&str) -> Option<Value>, saved: Option<&Value>) -> Choices {
        // Only what this build tool left (the app keeps one value per
        // workspace for each build tool's first project).
        let mut choices = match saved {
            Some(v) if v.get(CHOICES_KEY).is_some_and(Value::is_object) => v.clone(),
            _ => Value::Null,
        };
        self.retain(&mut choices);
        choices
    }

    fn retain(&self, choices: &mut Choices) {
        let Some(own) = choices.get_mut(CHOICES_KEY).and_then(Value::as_object_mut) else {
            return;
        };
        let packages: Vec<(String, &Package)> = self.packages().map(|p| (self.rel(p), p)).collect();
        own.retain(|rel, _| packages.iter().any(|(r, _)| r == rel));
        for (rel, package) in packages {
            let Some(chosen) = own.get_mut(&rel) else {
                continue;
            };
            for (key, list) in [("extras", &package.extras), ("groups", &package.groups)] {
                if let Some(names) = chosen.get_mut(key).and_then(Value::as_array_mut) {
                    names.retain(|n| {
                        n.as_str()
                            .is_some_and(|n| list.iter().any(|(name, _)| name == n))
                    });
                }
            }
        }
    }

    fn toggle(&self, choices: &mut Choices, node: &str) -> Result<(), String> {
        let (kind, (rel, name)) = unkey("extra", node)
            .map(|k| ("extra", k))
            .or_else(|| unkey("group", node).map(|k| ("group", k)))
            .ok_or_else(|| "Nothing to choose here".to_string())?;
        let package = self
            .package_at(rel)
            .ok_or_else(|| format!("No package at {rel}"))?;
        let list = if kind == "extra" {
            &package.extras
        } else {
            &package.groups
        };
        if !list.iter().any(|(n, _)| n == name) {
            return Err(format!("{} has no {kind} '{name}'", package.name));
        }
        let mut chosen = self.chosen(choices, rel);
        let names = if kind == "extra" {
            &mut chosen.extras
        } else {
            &mut chosen.groups
        };
        match names.iter().position(|n| n == name) {
            Some(ix) => {
                names.remove(ix);
            }
            None => {
                names.push(name.to_string());
                // In the file's order.
                names.sort_by_key(|n| list.iter().position(|(l, _)| l == n));
            }
        }
        self.set_chosen(choices, rel, chosen);
        Ok(())
    }

    fn presets(&self) -> Cow<'static, [Preset]> {
        let has = self
            .packages()
            .any(|p| !p.extras.is_empty() || !p.groups.is_empty());
        if !has {
            return Cow::Borrowed(&[]);
        }
        Cow::Borrowed(&[
            Preset {
                id: Cow::Borrowed("all"),
                label: Cow::Borrowed("All Extras and Groups"),
            },
            Preset {
                id: Cow::Borrowed("default"),
                label: Cow::Borrowed("Default Dependencies"),
            },
        ])
    }

    fn preset(&self, choices: &mut Choices, id: &str) {
        for package in self.packages() {
            let rel = self.rel(package);
            let chosen = match id {
                "all" => Chosen {
                    extras: package.extras.iter().map(|(n, _)| n.clone()).collect(),
                    groups: package.groups.iter().map(|(n, _)| n.clone()).collect(),
                },
                "default" => Chosen {
                    extras: Vec::new(),
                    groups: package.default_groups.clone(),
                },
                _ => return,
            };
            self.set_chosen(choices, &rel, chosen);
        }
    }

    fn launch(&self, choices: &Choices, node: &str, action: &str) -> Option<Launch> {
        if let Some((rel, name)) = unkey("script", node) {
            if action != "run" && action != "debug" {
                return None;
            }
            let package = self.package_at(rel)?;
            let script = package.scripts.iter().find(|s| s.name == name)?;
            return Some(self.script_launch(package, script));
        }
        if action != "run" {
            return None;
        }
        if let Some((rel, file)) = unkey("requirements", node) {
            let package = self.package_at(rel)?;
            package.requirements.iter().find(|(n, _)| n == file)?;
            return Some(self.requirements_launch(package, file));
        }
        let rel = node.strip_prefix("install:")?;
        let package = self.package_at(rel)?;
        let line = self.install_line(choices, rel)?;
        let name = match rel {
            "." => format!("Install {}", package.name),
            _ => format!("{}: Install", package.name),
        };
        Some(Launch {
            row: line.row(&name),
            debug: false,
        })
    }

    fn notes(&self, _: &Choices) -> Vec<String> {
        let mut notes = Vec::new();
        if let Manager::Uv(from) = self.manager {
            notes.push(format!("Installs run through uv ({from})"));
        }
        if self.unread > 0 {
            notes.push(format!(
                "{} more workspace members not read (the first {MEMBER_LIMIT} are)",
                self.unread
            ));
        }
        notes
    }
}

/// Whether one path segment matches a pattern's segment (`*` any run of
/// chars, `?` one).
fn segment_matches(pattern: &str, name: &str) -> bool {
    fn go(p: &[char], n: &[char]) -> bool {
        match (p.first(), n.first()) {
            (None, None) => true,
            (Some('*'), _) => go(&p[1..], n) || (!n.is_empty() && go(p, &n[1..])),
            (Some('?'), Some(_)) => go(&p[1..], &n[1..]),
            (Some(a), Some(b)) if a == b => go(&p[1..], &n[1..]),
            _ => false,
        }
    }
    let p: Vec<char> = pattern.chars().collect();
    let n: Vec<char> = name.chars().collect();
    go(&p, &n)
}

fn path_matches(pattern: &[&str], path: &[&str]) -> bool {
    match (pattern.first(), path.first()) {
        (None, None) => true,
        (Some(&"**"), _) => {
            path_matches(&pattern[1..], path)
                || (!path.is_empty() && path_matches(pattern, &path[1..]))
        }
        (Some(p), Some(n)) if segment_matches(p, n) => path_matches(&pattern[1..], &path[1..]),
        _ => false,
    }
}

fn segments(pattern: &str) -> Vec<&str> {
    pattern
        .split('/')
        .filter(|s| !s.is_empty() && *s != ".")
        .collect()
}

/// The folders below `root` that a uv workspace's `members` patterns
/// match, less those `exclude` matches, that hold a `pyproject.toml`:
/// sorted, each once, never the root itself nor a folder whose name
/// starts with a dot.
pub fn member_dirs(root: &Path, members: &[String], exclude: &[String]) -> Vec<PathBuf> {
    fn walk(
        dir: &Path,
        rel: &mut Vec<String>,
        pattern: &[&str],
        depth: usize,
        out: &mut Vec<Vec<String>>,
    ) {
        let Some((first, rest)) = pattern.split_first() else {
            if dir.join(MANIFEST).is_file() && !rel.is_empty() {
                out.push(rel.clone());
            }
            return;
        };
        if *first == "**" {
            walk(dir, rel, rest, depth, out);
            if depth == 0 {
                return;
            }
        }
        if !first.contains(['*', '?']) {
            rel.push(first.to_string());
            walk(&dir.join(first), rel, rest, depth, out);
            rel.pop();
            return;
        }
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        let mut names: Vec<String> = entries
            .flatten()
            .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
            .filter_map(|e| e.file_name().into_string().ok())
            .filter(|n| !n.starts_with('.') && !NOT_OURS.contains(&n.as_str()))
            .collect();
        names.sort();
        for name in names {
            rel.push(name.clone());
            if *first == "**" {
                walk(&dir.join(&name), rel, pattern, depth - 1, out);
            } else if segment_matches(first, &name) {
                walk(&dir.join(&name), rel, rest, depth, out);
            }
            rel.pop();
        }
    }
    let mut found: Vec<Vec<String>> = Vec::new();
    for pattern in members {
        walk(
            root,
            &mut Vec::new(),
            &segments(pattern),
            GLOB_DEPTH,
            &mut found,
        );
    }
    let excluded: Vec<Vec<&str>> = exclude.iter().map(|p| segments(p)).collect();
    found.retain(|rel| {
        let path: Vec<&str> = rel.iter().map(String::as_str).collect();
        !excluded.iter().any(|x| path_matches(x, &path))
    });
    found.sort();
    found.dedup();
    found
        .into_iter()
        .map(|rel| {
            rel.iter()
                .fold(root.to_path_buf(), |dir, part| dir.join(part))
        })
        .collect()
}

#[cfg(test)]
mod tests;
