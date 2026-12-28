//! A Go module (`go.mod`) or a workspace of them (`go.work`) as a
//! `weep_cargo::build::Project` (the Go pack's rung 5, `docs/go.md`): read
//! from the files alone ([`crate::modfile`]), nothing run.
//!
//! The tree, under each module (its path, its `go` and `toolchain` lines):
//! its main packages (each run as Fleet's `go` row, `weep_run::go`), its
//! requirements (direct, then indirect under a group of their own, each
//! with its replacement where one applies), its `tool` lines, its
//! `replace`, `exclude` and `retract` lines. A `go.work` is a node above
//! its `use` modules, with its own `replace` lines.
//!
//! What a node starts, each only on the user's click (rule 4): the module's
//! `go build ./...`, `go vet ./...`, `go generate ./...`, `go mod tidy`,
//! `go mod download`, `go mod vendor`; a requirement's `go get
//! <path>@latest`; a tool's `go tool <path>`; the workspace's `go work
//! sync` and `go work vendor`. Each is a `command` row of `go` in the
//! module's folder, under the workspace's toolchain, with the user's own
//! Go environment (`GOPROXY`, `GOFLAGS`: the click is the asking) but
//! `GOTOOLCHAIN=local` (the lead's decision of 2026-12-22, `docs/go.md`
//! "Decisions"): `go` then fetches only what `go.sum` names, unless the
//! command is one that changes it (`tidy`, `get`).

use crate::modfile::{ModFile, Require};
use serde_json::{json, Value};
use std::borrow::Cow;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use weep_cargo::build::{Action, ActionKind, Choices, Icon, Launch, Loaded, Node, Project, Words};

/// What the build tool's tool says and shows for Go (WEEP's words, an
/// estimate: Fleet has no Go build tool's tool, GoLand's "Go Modules" view
/// was not seen). The icon is the pack's own (`weep/file-go`), the glyph
/// the tui skin's file glyph.
pub const WORDS: Words = Words {
    name: Cow::Borrowed("Go"),
    icon: Cow::Borrowed("weep/file-go"),
    glyph: Cow::Borrowed("G"),
    units: Cow::Borrowed("Modules"),
    options: Cow::Borrowed("More"),
    empty: Cow::Borrowed("Open a folder with a go.mod to see its modules"),
    failed: Cow::Borrowed("go.mod was not read"),
    loading: Cow::Borrowed("Reading go.mod…"),
    refused: Cow::Borrowed("Not changed"),
};

/// The most source files a module's main packages are looked for among
/// (an estimate: a module's folder is walked once per read).
pub const FILE_LIMIT: usize = 5000;

/// A main package of a module.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Program {
    /// Its folder relative to the module's (`.`, `cmd/app`).
    pub rel: String,
    pub name: String,
    /// The file holding its `func main`'s package clause, for "Open
    /// Source File".
    pub file: Option<PathBuf>,
}

/// A module as read.
#[derive(Clone, Debug)]
pub struct Module {
    pub dir: PathBuf,
    pub file: ModFile,
    pub programs: Vec<Program>,
}

/// What was read at one manifest: a module, or a workspace's modules.
#[derive(Debug)]
pub struct GoProject {
    root: PathBuf,
    /// The `go.work`, where the project is a workspace.
    work: Option<ModFile>,
    modules: Vec<Module>,
    /// A `use` line whose folder holds no `go.mod`.
    missing: Vec<String>,
}

/// The project of the `go.work` in `dir`, else of its `go.mod`.
pub fn load(dir: &Path) -> Loaded {
    let work = dir.join("go.work");
    if work.is_file() {
        let text = std::fs::read_to_string(&work).map_err(|e| format!("go.work: {e}"))?;
        let file = ModFile::parse(&text);
        let mut modules = Vec::new();
        let mut missing = Vec::new();
        for used in &file.uses {
            let folder = dir.join(&used.text);
            match read_module(&folder) {
                Ok(module) => modules.push(module),
                Err(_) => missing.push(used.text.clone()),
            }
        }
        return Ok(Arc::new(GoProject {
            root: dir.to_path_buf(),
            work: Some(file),
            modules,
            missing,
        }));
    }
    let module = read_module(dir)?;
    Ok(Arc::new(GoProject {
        root: dir.to_path_buf(),
        work: None,
        modules: vec![module],
        missing: Vec::new(),
    }))
}

/// The module in `dir`: its `go.mod` and its main packages.
pub fn read_module(dir: &Path) -> Result<Module, String> {
    let text = std::fs::read_to_string(dir.join("go.mod")).map_err(|e| format!("go.mod: {e}"))?;
    let file = ModFile::parse(&text);
    if file.module.is_none() {
        return Err("go.mod: no module line".into());
    }
    let dir = normal(dir);
    let programs = programs_in(&dir);
    Ok(Module {
        dir,
        file,
        programs,
    })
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

/// The module's source files, relative to its folder: below it, but not
/// in a folder the `go` command skips nor in a nested module.
fn sources(dir: &Path) -> Vec<String> {
    let mut out = Vec::new();
    let mut stack = vec![PathBuf::new()];
    while let Some(rel) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(dir.join(&rel)) else {
            continue;
        };
        let mut entries: Vec<_> = entries.flatten().collect();
        entries.sort_by_key(|e| e.file_name());
        for entry in entries {
            let name = entry.file_name().to_string_lossy().into_owned();
            let path = rel.join(&name);
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            if kind.is_dir() {
                let nested = entry.path().join("go.mod").is_file();
                if !weep_run::go::skipped_folder(&name) && !nested {
                    stack.push(path);
                }
            } else if name.ends_with(".go") {
                out.push(path.to_string_lossy().replace('\\', "/"));
                if out.len() >= FILE_LIMIT {
                    return out;
                }
            }
        }
    }
    out
}

/// The main packages of the module in `dir`.
fn programs_in(dir: &Path) -> Vec<Program> {
    let files = sources(dir);
    let refs: Vec<&str> = files.iter().map(String::as_str).collect();
    weep_run::go::main_packages(dir, &refs)
        .into_iter()
        .map(|p| {
            let rel = match p.dir.strip_prefix(dir) {
                Ok(r) if r.as_os_str().is_empty() => ".".to_string(),
                Ok(r) => r.to_string_lossy().replace('\\', "/"),
                Err(_) => p.dir.display().to_string(),
            };
            let file = refs
                .iter()
                .filter(|f| {
                    let parent = Path::new(f).parent().unwrap_or(Path::new(""));
                    dir.join(parent) == p.dir && !f.ends_with("_test.go")
                })
                .map(|f| dir.join(f))
                .find(|f| {
                    std::fs::read_to_string(f)
                        .ok()
                        .and_then(|t| weep_run::go::head(&t))
                        .is_some_and(|h| h.package == "main" && !h.ignored)
                });
            Program {
                rel,
                name: p.name,
                file,
            }
        })
        .collect()
}

/// A `command` row of `go <args>` in `dir`: the user's own Go
/// environment but `GOTOOLCHAIN=local`, and `more` variables.
pub fn go_row(name: &str, args: &[&str], dir: &Path, more: &[(&str, &str)]) -> Value {
    let mut env = serde_json::Map::new();
    for (k, v) in weep_run::go::environment() {
        env.insert(k, v.into());
    }
    for (k, v) in more {
        env.insert(k.to_string(), (*v).into());
    }
    json!({
        "name": name,
        "type": "command",
        "program": weep_run::go::PROGRAM,
        "args": args,
        "workingDir": dir.display().to_string(),
        "environment": env,
    })
}

/// A module's actions: what its row starts on a click.
const MODULE_ACTIONS: &[(&str, &[&str])] = &[
    ("build", &["build", "./..."]),
    ("vet", &["vet", "./..."]),
    ("generate", &["generate", "./..."]),
    ("tidy", &["mod", "tidy"]),
    ("download", &["mod", "download"]),
    ("vendor", &["mod", "vendor"]),
];

/// A workspace's actions.
const WORK_ACTIONS: &[(&str, &[&str])] =
    &[("sync", &["work", "sync"]), ("vendor", &["work", "vendor"])];

fn line(args: &[&str]) -> String {
    format!("go {}", args.join(" "))
}

fn action(id: &'static str, label: String) -> Action {
    Action {
        id: Cow::Borrowed(id),
        kind: ActionKind::Run,
        label,
    }
}

fn group(id: String, label: &str, children: Vec<Node>) -> Option<Node> {
    (!children.is_empty()).then(|| Node {
        id,
        label: label.into(),
        note: children.len().to_string(),
        icon: Some(Icon::Group),
        children,
        ..Node::default()
    })
}

impl GoProject {
    fn rel(&self, module: &Module) -> String {
        match module.dir.strip_prefix(&self.root) {
            Ok(r) if r.as_os_str().is_empty() => ".".into(),
            Ok(r) => r.to_string_lossy().replace('\\', "/"),
            Err(_) => module.dir.display().to_string(),
        }
    }

    fn module_at(&self, rel: &str) -> Option<&Module> {
        self.modules.iter().find(|m| self.rel(m) == rel)
    }

    fn requirement(&self, module: &Module, rel: &str, r: &Require) -> Node {
        let version = r.version.as_ref().map(|v| v.text.as_str());
        let replaced = module.file.replacement(&r.path.text, version).or_else(|| {
            self.work
                .as_ref()
                .and_then(|w| w.replacement(&r.path.text, version))
        });
        let mut note = version.unwrap_or("").to_string();
        let mut file = None;
        let mut actions = Vec::new();
        match replaced {
            Some(rep) => {
                note.push_str(&format!(" ⇒ {}", rep.new.path.text));
                if let Some(v) = &rep.new.version {
                    note.push_str(&format!(" {}", v.text));
                }
                if rep.is_folder() {
                    let dir = module.dir.join(&rep.new.path.text);
                    file = Some(dir.join("go.mod")).filter(|f| f.is_file());
                }
            }
            None => actions.push(action(
                "get",
                line(&["get", &format!("{}@latest", r.path.text)]),
            )),
        }
        Node {
            id: format!("req:{rel}:{}", r.path.text),
            label: r.path.text.clone(),
            note,
            icon: Some(Icon::Library),
            tip: r.indirect.then(|| "indirect".to_string()),
            file,
            actions,
            ..Node::default()
        }
    }

    fn module_node(&self, module: &Module) -> Node {
        let rel = self.rel(module);
        let f = &module.file;
        let mut note = Vec::new();
        if let Some(go) = &f.go {
            note.push(format!("go {}", go.text));
        }
        if let Some(t) = &f.toolchain {
            note.push(format!("toolchain {}", t.text));
        }
        let mut children = Vec::new();
        let programs: Vec<Node> = module
            .programs
            .iter()
            .map(|p| Node {
                id: format!("main:{rel}:{}", p.rel),
                label: p.name.clone(),
                note: if p.rel == "." {
                    ".".into()
                } else {
                    format!("./{}", p.rel)
                },
                icon: Some(Icon::Program),
                file: p.file.clone(),
                actions: vec![action("run", format!("Run '{}'", p.name))],
                ..Node::default()
            })
            .collect();
        children.extend(group(format!("mains:{rel}"), "Programs", programs));
        let (direct, indirect): (Vec<&Require>, Vec<&Require>) =
            f.requires.iter().partition(|r| !r.indirect);
        let mut deps: Vec<Node> = direct
            .iter()
            .map(|r| self.requirement(module, &rel, r))
            .collect();
        deps.extend(group(
            format!("indirect:{rel}"),
            "Indirect",
            indirect
                .iter()
                .map(|r| self.requirement(module, &rel, r))
                .collect(),
        ));
        children.extend(group(format!("reqs:{rel}"), "Dependencies", deps));
        let tools: Vec<Node> = f
            .tools
            .iter()
            .map(|t| Node {
                id: format!("tool:{rel}:{}", t.text),
                label: t.text.rsplit('/').next().unwrap_or(&t.text).to_string(),
                note: t.text.clone(),
                icon: Some(Icon::Script),
                actions: vec![action("run", line(&["tool", &t.text]))],
                ..Node::default()
            })
            .collect();
        children.extend(group(format!("tools:{rel}"), "Tools", tools));
        children.extend(replaces(&rel, f));
        let excludes: Vec<Node> = f
            .excludes
            .iter()
            .enumerate()
            .map(|(ix, x)| Node {
                id: format!("exclude:{rel}:{ix}"),
                label: x.path.text.clone(),
                note: x
                    .version
                    .as_ref()
                    .map(|v| v.text.clone())
                    .unwrap_or_default(),
                ..Node::default()
            })
            .collect();
        children.extend(group(format!("excludes:{rel}"), "Excluded", excludes));
        let retracts: Vec<Node> = f
            .retracts
            .iter()
            .enumerate()
            .map(|(ix, r)| Node {
                id: format!("retract:{rel}:{ix}"),
                label: if r.low == r.high {
                    r.low.clone()
                } else {
                    format!("[{}, {}]", r.low, r.high)
                },
                note: r.rationale.clone().unwrap_or_default(),
                ..Node::default()
            })
            .collect();
        children.extend(group(format!("retracts:{rel}"), "Retracted", retracts));
        Node {
            id: format!("mod:{rel}"),
            label: f
                .module
                .as_ref()
                .map(|m| m.text.clone())
                .unwrap_or_default(),
            note: note.join(" · "),
            icon: Some(Icon::Unit),
            tip: Some(match &f.deprecated {
                Some(why) => format!("{} (deprecated: {why})", module.dir.display()),
                None => module.dir.display().to_string(),
            }),
            file: Some(module.dir.join("go.mod")),
            actions: MODULE_ACTIONS
                .iter()
                .map(|(id, args)| action(id, line(args)))
                .collect(),
            children,
            ..Node::default()
        }
    }
}

/// A file's `replace` lines as a group.
fn replaces(rel: &str, f: &ModFile) -> Option<Node> {
    let nodes = f
        .replaces
        .iter()
        .enumerate()
        .map(|(ix, r)| {
            let side = |v: &crate::modfile::Version| match &v.version {
                Some(version) => format!("{} {}", v.path.text, version.text),
                None => v.path.text.clone(),
            };
            Node {
                id: format!("replace:{rel}:{ix}"),
                label: side(&r.old),
                note: format!("⇒ {}", side(&r.new)),
                ..Node::default()
            }
        })
        .collect();
    group(format!("replaces:{rel}"), "Replaced", nodes)
}

impl Project for GoProject {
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
        if self.work.is_some() && same(manifest, &self.root.join("go.work")) {
            return true;
        }
        self.modules
            .iter()
            .any(|m| same(manifest, &m.dir.join("go.mod")))
    }

    /// A `go.work`'s folder is no module: the `go` command there takes
    /// every used module's packages at once (`./...`), so the module a
    /// file is in, the deepest one above it, is its part. A module read on
    /// its own is one part.
    fn part_of(&self, file: &Path) -> Option<PathBuf> {
        self.work.as_ref()?;
        self.modules
            .iter()
            .map(|m| m.dir.as_path())
            .filter(|dir| file.starts_with(dir))
            .max_by_key(|dir| dir.components().count())
            .map(Path::to_path_buf)
    }

    fn tree(&self, _: &Choices) -> Vec<Node> {
        let modules: Vec<Node> = self.modules.iter().map(|m| self.module_node(m)).collect();
        let Some(work) = &self.work else {
            return modules;
        };
        let mut children = modules;
        children.extend(replaces("work", work));
        let mut note = Vec::new();
        if let Some(go) = &work.go {
            note.push(format!("go {}", go.text));
        }
        if let Some(t) = &work.toolchain {
            note.push(format!("toolchain {}", t.text));
        }
        let name = self
            .root
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "go.work".into());
        vec![Node {
            id: "work".into(),
            label: name,
            note: note.join(" · "),
            icon: Some(Icon::Unit),
            tip: Some(self.root.join("go.work").display().to_string()),
            file: Some(self.root.join("go.work")),
            actions: WORK_ACTIONS
                .iter()
                .map(|(id, args)| action(id, line(args)))
                .collect(),
            children,
            ..Node::default()
        }]
    }

    fn launch(&self, _: &Choices, node: &str, action: &str) -> Option<Launch> {
        let launch = |row: Value| Some(Launch { row, debug: false });
        if node == "work" {
            let (_, args) = WORK_ACTIONS.iter().find(|(id, _)| *id == action)?;
            return launch(go_row(&line(args), args, &self.root, &[]));
        }
        if let Some(rel) = node.strip_prefix("mod:") {
            let module = self.module_at(rel)?;
            let (_, args) = MODULE_ACTIONS.iter().find(|(id, _)| *id == action)?;
            // `go mod vendor` refuses to run in a workspace's mode.
            let more: &[(&str, &str)] = if action == "vendor" {
                &[("GOWORK", "off")]
            } else {
                &[]
            };
            let name = format!("{} ({})", line(args), module_name(module));
            return launch(go_row(&name, args, &module.dir, more));
        }
        let (kind, rest) = node.split_once(':')?;
        let (rel, item) = rest.split_once(':')?;
        let module = self.module_at(rel)?;
        match (kind, action) {
            ("main", "run") => {
                let p = module.programs.iter().find(|p| p.rel == item)?;
                let dir = module.dir.join(&p.rel);
                let row = weep_run::go::package_row(&p.name, &dir, Some(&module.dir), &self.root);
                launch(row)
            }
            ("req", "get") => {
                let target = format!("{item}@latest");
                let args = ["get", target.as_str()];
                launch(go_row(&line(&args), &args, &module.dir, &[]))
            }
            ("tool", "run") => {
                let args = ["tool", item];
                launch(go_row(&line(&args), &args, &module.dir, &[]))
            }
            _ => None,
        }
    }

    fn reads_again_after(&self, node: &str, action: &str) -> bool {
        // What changes `go.mod`, `go.sum`, `go.work` or the module cache
        // (the joined tree, py-int's seam): the tree is read again when
        // it ends.
        match node {
            "work" => matches!(action, "sync" | "vendor"),
            _ if node.starts_with("mod:") => matches!(action, "tidy" | "download" | "vendor"),
            _ if node.starts_with("req:") => action == "get",
            _ => false,
        }
    }

    fn notes(&self, _: &Choices) -> Vec<String> {
        self.missing
            .iter()
            .map(|m| format!("go.work uses {m}, which holds no go.mod"))
            .collect()
    }
}

/// A module's short name: its path's last element.
fn module_name(module: &Module) -> String {
    let path = module
        .file
        .module
        .as_ref()
        .map(|m| m.text.as_str())
        .unwrap_or("");
    path.rsplit('/').next().unwrap_or(path).to_string()
}

#[cfg(test)]
mod tests;
