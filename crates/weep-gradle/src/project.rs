//! A Gradle build as a `weep_cargo::build::Project` (the Java and Kotlin
//! pack's rung 5, `docs/java.md`): its projects from the settings script
//! read as text ([`crate::script`]), or from Gradle's own list once the
//! user has asked for it ([`crate::tasks`]); nothing runs before a click.
//!
//! The tree, under each project (its name, its path): its tasks (Gradle's
//! listing by group, else those its plugins bring), its dependencies as
//! its build script writes them (a catalog's alias read through
//! `gradle/libs.versions.toml`), its subprojects nested.
//!
//! What a node starts, each only on the user's click (rule 4): a task
//! (`gradle :app:run`; a root's task by its bare name, which Gradle runs
//! in every project that has it), **Reload project** (WEEP's init script's
//! `weepTasks`: Gradle configures the build, fetching the plugins and
//! scripts it lacks, and lists its projects and tasks) and **Download
//! dependencies** (its `weepResolve`), after both of which the projects
//! are read again. These may use the network: they are the user's own
//! (decision 10); what WEEP starts by itself never runs Gradle (JDT LS'
//! import is offline and behind rung 1's guard).
//!
//! Each is Fleet's `gradle` row (`weep_run::jvm`, since the join), run in
//! the build's root by the program [`program`] picks (the one rule,
//! `weep_run::jvm::program`), under the workspace's JDK (the toolchain's
//! resolver gives `JAVA_HOME`).

use crate::catalog::{self, Catalog};
use crate::script::{self, Dependency, Settings};
use crate::tasks::{self, Listed, Task};
use serde_json::Value;
use std::borrow::Cow;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use weep_cargo::build::{Action, ActionKind, Choices, Icon, Launch, Loaded, Node, Project, Words};
use weep_maven::program as tools;

/// What the build tool's tool says and shows for Gradle (WEEP's words, an
/// estimate: Fleet's Gradle tool was not reachable offline, IDEA's was not
/// seen). The icon is the pack's Groovy file icon (Fleet's own shows
/// `build.gradle` with Gradle's elephant, which WEEP does not take); the
/// glyph the tui skin's.
pub const WORDS: Words = Words {
    name: Cow::Borrowed("Gradle"),
    icon: Cow::Borrowed("weep/file-groovy"),
    glyph: Cow::Borrowed("▲"),
    units: Cow::Borrowed("Projects"),
    options: Cow::Borrowed("More"),
    empty: Cow::Borrowed("Open a folder with a Gradle build to see its projects"),
    failed: Cow::Borrowed("The Gradle build was not read"),
    loading: Cow::Borrowed("Reading the Gradle build…"),
    refused: Cow::Borrowed("Not changed"),
};

/// The settings scripts' names, Groovy's first.
pub const SETTINGS: [&str; 2] = ["settings.gradle", "settings.gradle.kts"];
/// The build scripts' names.
pub const BUILDS: [&str; 2] = ["build.gradle", "build.gradle.kts"];

pub use tools::{
    gradle_user_home, gradle_wrapper as wrapper, gradle_wrapper_installed as wrapper_installed,
    gradle_wrapper_url as wrapper_url, How, Program,
};

/// The Gradle version a wrapper's URL names (`8.14.4`).
pub fn wrapper_version(url: &str) -> Option<String> {
    tools::gradle_wrapper_version(url)
}

/// The root project's action that runs the wrapper once so that its
/// distribution is downloaded ("Download the wrapper's Gradle"), offered
/// while the build has a wrapper whose distribution is not downloaded.
pub const DOWNLOAD_WRAPPER: &str = "download-wrapper";

/// The program for the build in `root`: the one rule
/// (`weep_run::jvm::program`).
pub fn program(root: &Path) -> Program {
    tools::gradle(root)
}

/// One project of the build.
#[derive(Clone, Debug)]
pub struct Sub {
    /// Gradle's path (`:`, `:app`, `:libs:core`).
    pub path: String,
    pub name: String,
    pub dir: PathBuf,
    /// Its build script, where it has one.
    pub script: Option<PathBuf>,
    pub tasks: Vec<Task>,
    pub dependencies: Vec<Dependency>,
}

/// A build as read.
#[derive(Debug)]
pub struct GradleProject {
    root: PathBuf,
    projects: Vec<Sub>,
    settings: Settings,
    catalog: Option<Catalog>,
    /// The tasks are Gradle's own listing.
    listed: bool,
    program: Program,
    /// WEEP's cache folder (the listing and the init script).
    cache: Option<PathBuf>,
}

/// The build's root for a script in `dir`: the nearest folder at or above
/// it with a settings script; `dir` itself where none is.
pub fn build_root(dir: &Path) -> PathBuf {
    dir.ancestors()
        .find(|d| SETTINGS.iter().any(|s| d.join(s).is_file()))
        .unwrap_or(dir)
        .to_path_buf()
}

fn script_in(dir: &Path) -> Option<PathBuf> {
    BUILDS.iter().map(|b| dir.join(b)).find(|p| p.is_file())
}

fn modified(p: &Path) -> Option<std::time::SystemTime> {
    std::fs::metadata(p).and_then(|m| m.modified()).ok()
}

/// The build of the script (or settings script, or catalog) in `dir`.
pub fn load(dir: &Path) -> Loaded {
    load_with(dir, tools::cache_dir())
}

/// [`load`] with WEEP's cache folder given (tests).
pub fn load_with(dir: &Path, cache: Option<PathBuf>) -> Loaded {
    load_choosing(dir, cache, &program)
}

/// [`load_with`] with the rule's choice for the build's root given
/// (tests).
pub fn load_choosing(
    dir: &Path,
    cache: Option<PathBuf>,
    choose: &dyn Fn(&Path) -> Program,
) -> Loaded {
    // A catalog's folder (`gradle/`): its build's.
    let dir = if dir.file_name().is_some_and(|n| n == "gradle") && dir.join(catalog::FILE).is_file()
    {
        dir.parent().unwrap_or(dir)
    } else {
        dir
    };
    let root = build_root(dir);
    let settings_file = SETTINGS.iter().map(|s| root.join(s)).find(|p| p.is_file());
    let settings = settings_file
        .as_ref()
        .and_then(|f| std::fs::read_to_string(f).ok())
        .map(|t| script::settings(&t))
        .unwrap_or_default();
    if settings_file.is_none() && script_in(&root).is_none() {
        return Err("no settings.gradle or build.gradle here".into());
    }
    let catalog = std::fs::read_to_string(root.join("gradle").join(catalog::FILE))
        .ok()
        .map(|t| catalog::parse(&t));
    // Gradle's own listing, while no script is newer than it.
    let listing = cache.as_ref().and_then(|c| {
        let file = tasks::listing_file(c, &root);
        let at = modified(&file)?;
        let text = std::fs::read_to_string(&file).ok()?;
        Some((at, tasks::read_listing(&text)?))
    });
    let root_name = settings.name.clone().unwrap_or_else(|| {
        root.file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default()
    });
    let mut projects: Vec<(String, String, PathBuf)> = vec![(":".into(), root_name, root.clone())];
    for path in &settings.projects {
        let dir = match settings.dirs.iter().find(|(p, _)| p == path) {
            Some((_, d)) => root.join(d),
            None => root.join(path.trim_start_matches(':').replace(':', "/")),
        };
        let name = path.rsplit(':').next().unwrap_or(path).to_string();
        projects.push((path.clone(), name, dir));
    }
    let scripts_newest = projects
        .iter()
        .filter_map(|(_, _, d)| script_in(d))
        .chain(settings_file.clone())
        .filter_map(|p| modified(&p))
        .max();
    let listing: Option<Vec<Listed>> =
        listing.and_then(|(at, l)| scripts_newest.is_none_or(|s| s <= at).then_some(l));
    let listed = listing.is_some();
    if let Some(l) = &listing {
        projects = l
            .iter()
            .map(|p| (p.path.clone(), p.name.clone(), p.dir.clone()))
            .collect();
    }
    let projects = projects
        .into_iter()
        .map(|(path, name, dir)| {
            let script = script_in(&dir);
            let text = script
                .as_ref()
                .and_then(|s| std::fs::read_to_string(s).ok())
                .unwrap_or_default();
            let tasks = match listing
                .as_ref()
                .and_then(|l| l.iter().find(|p| p.path == path))
            {
                Some(p) => p.tasks.clone(),
                None => tasks::from_plugins(&script::plugins(&text)),
            };
            Sub {
                dependencies: script::dependencies(&text),
                path,
                name,
                dir,
                script,
                tasks,
            }
        })
        .collect();
    Ok(Arc::new(GradleProject {
        program: choose(&root),
        root,
        projects,
        settings,
        catalog,
        listed,
        cache,
    }))
}

fn run(id: &'static str, label: String) -> Action {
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

/// The row of `gradle <words>` in `dir`: Fleet's `gradle` row
/// (`weep_run::jvm`), the trailing words that are no options its `tasks`,
/// what stands before them its `args` (Gradle takes options after tasks
/// too). The program is the type's own choice, [`program`]'s rule.
pub fn gradle_row(name: &str, words: &[String], dir: &Path) -> Value {
    let at = words
        .iter()
        .rposition(|w| w.starts_with('-'))
        .map_or(0, |ix| ix + 1);
    weep_run::jvm::gradle_row(name, &words[at..], &words[..at], dir)
}

/// What a task is run by from the build's root: a subproject's by its
/// path, the root's by its bare name.
pub fn task_target(project: &str, task: &str) -> String {
    if project == ":" {
        task.to_string()
    } else {
        format!("{project}:{task}")
    }
}

impl GradleProject {
    pub fn projects(&self) -> &[Sub] {
        &self.projects
    }

    fn sub(&self, path: &str) -> Option<&Sub> {
        self.projects.iter().find(|p| p.path == path)
    }

    /// The direct subprojects of `path`.
    fn children_of<'a>(&'a self, path: &'a str) -> impl Iterator<Item = &'a Sub> + 'a {
        self.projects.iter().filter(move |p| {
            if p.path == ":" {
                return false;
            }
            let parent = match p.path.rsplit_once(':') {
                Some(("", _)) => ":",
                Some((parent, _)) => parent,
                None => return false,
            };
            parent == path
        })
    }

    fn dependency_node(&self, sub: &Sub, ix: usize, d: &Dependency) -> Node {
        let (label, version) = match &d.alias {
            Some(alias) => match self.catalog.as_ref().and_then(|c| c.library(alias)) {
                Some(lib) => {
                    let v = lib.version.as_ref().map(|v| v.text.clone()).or_else(|| {
                        let r = lib.version_ref.as_ref()?;
                        self.catalog
                            .as_ref()?
                            .version(&r.text)
                            .map(|w| w.text.clone())
                    });
                    (format!("{}:{}", lib.group, lib.artifact), v)
                }
                None => (format!("libs.{alias}"), None),
            },
            None => (
                format!("{}:{}", d.group, d.artifact),
                d.version.as_ref().map(|v| v.text.clone()),
            ),
        };
        let note = match version {
            Some(v) => format!("{v} · {}", d.configuration),
            None => d.configuration.clone(),
        };
        Node {
            id: format!("dep:{}:{ix}", sub.path),
            label,
            note,
            icon: Some(Icon::Library),
            file: sub.script.clone(),
            ..Node::default()
        }
    }

    fn project_node(&self, sub: &Sub) -> Node {
        let path = &sub.path;
        let mut children = Vec::new();
        // Tasks by Gradle's group, its "other" (no group) last.
        let mut groups: Vec<&str> = Vec::new();
        for t in &sub.tasks {
            if !t.group.is_empty() && !groups.contains(&t.group.as_str()) {
                groups.push(&t.group);
            }
        }
        groups.sort_unstable();
        if sub.tasks.iter().any(|t| t.group.is_empty()) {
            groups.push("");
        }
        let task_nodes = |group: &str| -> Vec<Node> {
            let mut list: Vec<&Task> = sub.tasks.iter().filter(|t| t.group == group).collect();
            list.sort_by(|a, b| a.name.cmp(&b.name));
            list.into_iter()
                .map(|t| Node {
                    id: format!("task:{path}:{}", t.name),
                    label: t.name.clone(),
                    icon: Some(Icon::Script),
                    tip: (!t.description.is_empty()).then(|| t.description.clone()),
                    actions: vec![run("run", format!("gradle {}", task_target(path, &t.name)))],
                    ..Node::default()
                })
                .collect()
        };
        let by_group: Vec<Node> = groups
            .iter()
            .filter_map(|g| {
                let label = if g.is_empty() { "other" } else { g };
                group(format!("tasks:{path}:{label}"), label, task_nodes(g))
            })
            .collect();
        if let Some(mut tasks) = group(format!("tasks:{path}"), "Tasks", by_group) {
            tasks.note = if self.listed {
                sub.tasks.len().to_string()
            } else {
                "from the build script".into()
            };
            children.push(tasks);
        }
        let deps: Vec<Node> = sub
            .dependencies
            .iter()
            .enumerate()
            .map(|(ix, d)| self.dependency_node(sub, ix, d))
            .collect();
        children.extend(group(format!("deps:{path}"), "Dependencies", deps));
        let subs: Vec<Node> = self
            .children_of(path)
            .map(|s| self.project_node(s))
            .collect();
        children.extend(group(format!("projects:{path}"), "Projects", subs));
        let root = path == ":";
        let mut actions = Vec::new();
        let mut note = path.clone();
        let mut tip = sub.dir.display().to_string();
        if root {
            actions.push(run("reload", "Reload project".into()));
            actions.push(run("download", "Download dependencies".into()));
            if self.wrapper_not_downloaded() {
                actions.push(run(
                    DOWNLOAD_WRAPPER,
                    tools::Tool::Gradle.download_label().into(),
                ));
            }
            note = match (
                &self.program.how,
                wrapper_url(&self.root).and_then(|u| wrapper_version(&u)),
            ) {
                (How::Wrapper | How::WrapperDownloads(_), Some(v)) => {
                    format!("Gradle {v} (wrapper)")
                }
                (How::Wrapper | How::WrapperDownloads(_), None) => "gradlew".into(),
                (How::Path | How::Home, _) => "gradle".into(),
            };
            tip = format!("{tip} · {}", self.program.program);
        }
        Node {
            id: format!("project:{path}"),
            label: sub.name.clone(),
            note,
            icon: Some(Icon::Unit),
            tip: Some(tip),
            file: sub.script.clone().or_else(|| {
                root.then(|| {
                    SETTINGS
                        .iter()
                        .map(|s| self.root.join(s))
                        .find(|p| p.is_file())
                })
                .flatten()
            }),
            actions,
            children,
            ..Node::default()
        }
    }

    /// Whether the build has a wrapper whose distribution is not
    /// downloaded (the download is offered).
    fn wrapper_not_downloaded(&self) -> bool {
        tools::wrapper_not_downloaded(tools::Tool::Gradle, &self.program, &self.root)
    }

    /// The row of `gradle <args>` in the build's root.
    fn row(&self, name: String, args: Vec<String>) -> Value {
        gradle_row(&name, &args, &self.root)
    }

    /// The init script's arguments and the listing's file, the script
    /// written into WEEP's cache.
    fn with_init(&self, task: &str) -> Option<Vec<String>> {
        let cache = self.cache.as_ref()?;
        let script = tasks::init_script(cache).ok()?;
        let mut args = vec![
            "--init-script".to_string(),
            script.display().to_string(),
            "--no-configuration-cache".to_string(),
        ];
        if task == "weepTasks" {
            args.push(format!(
                "-PweepOut={}",
                tasks::listing_file(cache, &self.root).display()
            ));
        }
        args.push(task.into());
        Some(args)
    }
}

impl Project for GradleProject {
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
        let Some(dir) = manifest.parent() else {
            return false;
        };
        let name = manifest.file_name().and_then(|n| n.to_str()).unwrap_or("");
        if name == catalog::FILE {
            return same(dir, &self.root.join("gradle"));
        }
        if SETTINGS.contains(&name) {
            return same(dir, &self.root);
        }
        BUILDS.contains(&name) && self.projects.iter().any(|p| same(dir, &p.dir))
    }

    fn output_dir(&self) -> Option<PathBuf> {
        Some(self.root.join("build"))
    }

    fn tree(&self, _: &Choices) -> Vec<Node> {
        self.sub(":")
            .map(|r| vec![self.project_node(r)])
            .unwrap_or_default()
    }

    fn launch(&self, _: &Choices, node: &str, action: &str) -> Option<Launch> {
        let launch = |row: Value| Some(Launch { row, debug: false });
        let name = || self.sub(":").map_or(String::new(), |r| r.name.clone());
        if node == "project::" && action == DOWNLOAD_WRAPPER {
            if !self.wrapper_not_downloaded() {
                return None;
            }
            let script = wrapper(&self.root)?;
            let label = tools::Tool::Gradle.download_label();
            return launch(weep_run::jvm::wrapper_download_row(
                &format!("{label} ({})", name()),
                &script,
                &self.root,
            ));
        }
        if node == "project::" {
            let (label, task) = match action {
                "reload" => ("Reload project", "weepTasks"),
                "download" => ("Download dependencies", "weepResolve"),
                _ => return None,
            };
            let args = self.with_init(task)?;
            return launch(self.row(format!("{label} ({})", name()), args));
        }
        let rest = node.strip_prefix("task:")?;
        if action != "run" {
            return None;
        }
        let (path, task) = rest.rsplit_once(':')?;
        let path = if path.is_empty() { ":" } else { path };
        let sub = self.sub(path)?;
        sub.tasks.iter().find(|t| t.name == task)?;
        let target = task_target(path, task);
        launch(self.row(format!("gradle {target}"), vec![target]))
    }

    fn reads_again_after(&self, node: &str, action: &str) -> bool {
        node == "project::" && matches!(action, "reload" | "download" | DOWNLOAD_WRAPPER)
    }

    fn notes(&self, _: &Choices) -> Vec<String> {
        let mut out = Vec::new();
        if !self.listed {
            out.push(
                "Tasks are read from the build scripts; Reload project asks Gradle for all of them"
                    .to_string(),
            );
        }
        for b in &self.settings.included_builds {
            out.push(format!("The included build {b} is not shown"));
        }
        // The machine's Gradle in place of the wrapper, said (decision 39).
        out.extend(tools::passed_over(
            tools::Tool::Gradle,
            &self.program,
            &self.root,
        ));
        if let How::WrapperDownloads(url) = &self.program.how {
            let from = tools::host(url).unwrap_or("its distributionUrl");
            out.push(if from == "services.gradle.org" {
                format!("gradlew downloads Gradle from {from} on the first click")
            } else {
                format!("gradlew downloads Gradle from {from} (not services.gradle.org) on the first click")
            });
        }
        out
    }
}

#[cfg(test)]
mod tests;
