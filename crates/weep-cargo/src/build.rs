//! What the build tool's tool and the Coverage tool ask of any build tool
//! (`docs/roadmap.md`, M12): nothing in here names one.
//!
//! - A [`Project`] is what a build tool reads at one manifest: a tree of
//!   [`Node`]s (cargo: packages, their targets, their features; a script
//!   runner: its scripts), each with what it can start ([`Action`]) and,
//!   where it is a choice, a check box ([`Check`]). The choices are the
//!   project's own to read and change; the app keeps them as JSON
//!   ([`Choices`]) and shows what [`Project::tree`] makes of them.
//! - A [`Launch`] is what an action starts: a `run.json` row, which
//!   the app runs as it runs any other.
//! - [`Coverage`] is a coverage run's result: per file, per line, the hits
//!   ([`FileHits`], [`LineHits`]); [`Coverer`] is how a build tool makes
//!   one.
//! - [`Words`] is what the tool says and shows for one build tool: its
//!   name, its icon, the empty tool's text.
//!
//! [`discover`] and [`uncovered`] say which manifests of a workspace are
//! read: every one a project read before does not already cover.

use crate::command::Processes;
use serde_json::Value;
use std::borrow::Cow;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// A project's choices (cargo: the features chosen per package), in the
/// form their build tool reads and writes; `Null` is "nothing chosen".
pub type Choices = Value;

/// What a node's row shows before its label. The app has a picture and a
/// terminal glyph for each.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Icon {
    /// A unit of the build tool (a package, a module): the tool's own icon.
    Unit,
    Library,
    Macro,
    Program,
    Example,
    Test,
    Bench,
    /// Something the build runs for itself (a build script).
    BuildStep,
    /// A named command line (a script, a task).
    Script,
    /// A group of choices (features, profiles).
    Options,
    /// Any other group.
    Group,
}

/// How an action starts what it starts.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ActionKind {
    Run,
    Debug,
}

/// Something a node starts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Action {
    /// The action's name within its node (`run`, `debug`, `test`).
    pub id: Cow<'static, str>,
    pub kind: ActionKind,
    /// The menu row's words (`Run 'app'`).
    pub label: String,
}

/// A node's check box.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Check {
    pub on: bool,
    /// Whether a click changes it (a choice something else keeps on does
    /// not).
    pub can_toggle: bool,
}

/// A row of a project's tree.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Node {
    /// Its name within the project, stable across reads: what folds,
    /// toggles and launches are asked by.
    pub id: String,
    pub label: String,
    /// The secondary text after the label.
    pub note: String,
    pub icon: Option<Icon>,
    /// The row's tooltip.
    pub tip: Option<String>,
    /// The file "Open Source File" opens.
    pub file: Option<PathBuf>,
    /// What it starts; the first is what a double click or Enter starts.
    pub actions: Vec<Action>,
    pub check: Option<Check>,
    /// A node with children folds.
    pub children: Vec<Node>,
}

impl Node {
    /// The node with this id, in this node or below it.
    pub fn find(&self, id: &str) -> Option<&Node> {
        if self.id == id {
            return Some(self);
        }
        self.children.iter().find_map(|c| c.find(id))
    }

    /// The action that starts with a double click.
    pub fn primary(&self) -> Option<&Action> {
        self.actions.first()
    }

    /// The action of this kind, the first of several.
    pub fn action(&self, kind: ActionKind) -> Option<&Action> {
        self.actions.iter().find(|a| a.kind == kind)
    }
}

/// The node with this id in a tree.
pub fn find<'a>(nodes: &'a [Node], id: &str) -> Option<&'a Node> {
    nodes.iter().find_map(|n| n.find(id))
}

/// What an action starts.
#[derive(Clone, Debug, PartialEq)]
pub struct Launch {
    /// The `run.json` row that runs it (`name`, `type` and the
    /// type's own fields).
    pub row: Value,
    /// Whether a debug session of the row launches what it runs (one
    /// executable that is what runs).
    pub debug: bool,
}

/// A place in a manifest's own text that starts something (a script's
/// entry): the gutter shows a run icon on its line, as on a run.json
/// row's.
#[derive(Clone, Debug, PartialEq)]
pub struct Place {
    /// The chars of its name in the text. The icon follows them through
    /// edits and goes when one touches them, until the text is read again.
    pub name: std::ops::Range<usize>,
    pub launch: Launch,
}

/// The places of a manifest's text: the manifest's path, the workspace's
/// root, the text as the editor has it (saved or not). Reads nothing else
/// and starts nothing.
pub type Places = fn(&Path, &Path, &str) -> Vec<Place>;

/// A bulk change of the choices (the tool's "⋯" menu).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Preset {
    pub id: Cow<'static, str>,
    pub label: Cow<'static, str>,
}

/// A settings key the choices are written to, for whoever else reads them
/// (cargo's features: the language server's keys).
#[derive(Clone, Debug, PartialEq)]
pub struct Setting {
    pub key: &'static str,
    /// What the choices make it.
    pub value: Value,
    /// What an absent key means.
    pub default: Value,
}

/// A build tool supplied at run time: what reads its projects. The
/// supplying side of the seam, free of how it is supplied (`weep-plugin`
/// adapts a pack's component to it); [`crate::BuildTool::external`] makes
/// it a build tool.
pub trait External: Send + Sync {
    /// The project of the manifest in the folder `dir`. Blocking.
    fn load(&self, dir: &Path) -> Loaded;
}

/// What a build tool read at one manifest.
pub trait Project: Send + Sync + std::fmt::Debug {
    /// The folder the build tool takes as the project's root.
    fn root(&self) -> &Path;

    /// Whether the manifest at `path` was read as part of this project (a
    /// member's), so that it is not read again as a project of its own.
    fn covers(&self, manifest: &Path) -> bool;

    /// The folder of the project's own part that `file` lies in, where
    /// the project is several parts the tool's commands run in one at a
    /// time (a workspace file over its members): a run of everything that
    /// no row gives a folder starts there for the active file, not at the
    /// root, where it would take every part at once and fail with any one
    /// of them. `None`: the project is one part, or the file is in none.
    fn part_of(&self, _file: &Path) -> Option<PathBuf> {
        None
    }

    /// Where the build tool builds (cargo's target directory).
    fn output_dir(&self) -> Option<PathBuf> {
        None
    }

    /// The tree under `choices`.
    fn tree(&self, choices: &Choices) -> Vec<Node>;

    /// The choices a project starts with: what the settings say
    /// ([`Project::settings`]' keys, through `setting`), with `saved` (what
    /// [`Project::toggle`] last left, kept by the app) in their place
    /// while it says the same.
    fn choices(&self, _setting: &dyn Fn(&str) -> Option<Value>, _saved: Option<&Value>) -> Choices {
        Value::Null
    }

    /// `choices` without what the project no longer has.
    fn retain(&self, _choices: &mut Choices) {}

    /// Whether the choices are the settings' alone (`choices` reads them
    /// whole): then each read of the projects takes them from the
    /// settings again, so a key another action wrote shows at once (.NET's
    /// active solution).
    fn choices_follow_settings(&self) -> bool {
        false
    }

    /// A click on the check box of the node `node`.
    fn toggle(&self, _choices: &mut Choices, _node: &str) -> Result<(), String> {
        Err("Nothing to choose here".into())
    }

    fn presets(&self) -> Cow<'static, [Preset]> {
        Cow::Borrowed(&[])
    }

    /// The preset `id` applied.
    fn preset(&self, _choices: &mut Choices, _id: &str) {}

    /// What the action `action` of the node `node` starts.
    fn launch(&self, choices: &Choices, node: &str, action: &str) -> Option<Launch>;

    /// Whether the projects are read again when what the action `action`
    /// of the node `node` started ends (an install: what it leaves can
    /// change what the tree shows).
    fn reads_again_after(&self, _node: &str, _action: &str) -> bool {
        false
    }

    /// The settings keys the choices are written to.
    fn settings(&self, _choices: &Choices) -> Vec<Setting> {
        Vec::new()
    }

    /// What to say under the tree (where the settings' form of the choices
    /// says less than the choices).
    fn notes(&self, _choices: &Choices) -> Vec<String> {
        Vec::new()
    }
}

/// What the tool says and shows for one build tool. The words are WEEP's
/// own (estimates, `docs/fleet-probe.md`); a build tool supplied at run
/// time has its own ([`Words::named`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Words {
    /// The build tool's name (`Cargo`).
    pub name: Cow<'static, str>,
    /// The asset of its icon and its glyph in the tui skin.
    pub icon: Cow<'static, str>,
    pub glyph: Cow<'static, str>,
    /// The header over the tree: what its top rows are (`Packages`).
    pub units: Cow<'static, str>,
    /// The tooltip of the "⋯" button (`Features`).
    pub options: Cow<'static, str>,
    /// The empty tool's text where no manifest was found.
    pub empty: Cow<'static, str>,
    /// The empty tool's title where reading failed.
    pub failed: Cow<'static, str>,
    /// While it reads.
    pub loading: Cow<'static, str>,
    /// The notification's title when a check box is refused.
    pub refused: Cow<'static, str>,
}

impl Words {
    /// The words of a build tool known by its name alone (one supplied at
    /// run time): the build tool's tool's own icon, WEEP's sentences.
    pub fn named(name: &str, manifest: &str) -> Words {
        Words {
            name: Cow::Owned(name.to_string()),
            icon: Cow::Borrowed("expui/toolwindows/build"),
            glyph: Cow::Borrowed("◆"),
            units: Cow::Borrowed("Projects"),
            options: Cow::Borrowed("More"),
            empty: Cow::Owned(format!(
                "Open a folder with a {manifest} to see its projects"
            )),
            failed: Cow::Owned(format!("{manifest} was not read")),
            loading: Cow::Owned(format!("Reading {manifest}…")),
            refused: Cow::Borrowed("Not changed"),
        }
    }
}

/// One line of one file in a coverage run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LineHits {
    /// 0-based.
    pub line: usize,
    pub hits: u64,
    /// It ran, but a branch on it never went one of its ways.
    pub partial: bool,
}

/// One file of a coverage run: the lines that hold code.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileHits {
    pub path: PathBuf,
    pub lines: Vec<LineHits>,
}

/// What a finished coverage run left.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Coverage {
    pub files: Vec<FileHits>,
    /// How it was measured, for the tool's status line (`cargo llvm-cov`).
    pub through: String,
    /// The tests failed (the lines cover what ran): the build tool's words.
    pub tests_failed: Option<String>,
}

/// A coverage run: the project's root, where it builds, the arguments,
/// and what starts its processes (every one that may take long).
pub type CoverageRun =
    fn(&Path, Option<&Path>, &[String], &dyn Processes) -> Result<Coverage, String>;

/// A build tool whose compiler and checkers print their findings as text
/// lines `<file>:<line>[:<column>]: <message>`, the file relative to the
/// folder the step ran in (or absolute, or a `file://` URI), maybe after a
/// word of the tool's own (`vet: `): what a run tab reads of such a step
/// for the Problems tool. No language's form is named here: a build tool
/// gives its own words, files and commands. The forms read (the Java and
/// Kotlin pack's rung 5 added all but the first, `docs/java.md`):
///
/// - `<file>:<line>[:<column>]: <message>` (Go, `javac`, `kotlinc`);
/// - `<file>:<line>:<column> <message>`, the message after a blank
///   (Kotlin's compiler under Gradle, `e: file:///…/A.kt:3:5 …`);
/// - `<file>:[<line>,<column>] <message>` (Maven's compiler plugin);
/// - `<file>: <message> @ line <line>, column <column>` (Maven's model
///   reader on a `pom.xml`).
///
/// A message that starts with `error: ` or `warning: ` says its level
/// there (`javac`'s, `kotlinc`'s); a prefix that is a warning's word (`w: `,
/// `[WARNING] `) says the line is a warning; every other finding is an
/// error: the step failed by it.
#[derive(Clone, Copy, Debug)]
pub struct TextLines {
    /// Who the Problems tool says reported them (the code's prefix).
    pub source: &'static str,
    /// Words a line may start with before its file.
    pub prefixes: &'static [&'static str],
    /// The extensions a line's file has (the tool's sources'), so that a
    /// program's own output of another form is left alone.
    pub extensions: &'static [&'static str],
    /// Whether a step's program and arguments are one whose lines are
    /// read (a build, a check, a run that builds first).
    pub reads: fn(&str, &[String]) -> bool,
}

/// Whether a line's leading word says it is a warning (`w: `,
/// `[WARNING] `, `warning: `).
fn warns(prefix: &str) -> bool {
    let word = prefix
        .trim()
        .trim_matches(|c| matches!(c, '[' | ']' | ':'))
        .to_ascii_lowercase();
    matches!(word.as_str(), "w" | "warn" | "warning")
}

/// `%xx` escapes of a `file://` URI's path decoded.
fn percent_decoded(path: &str) -> String {
    let bytes = path.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(b) = u8::from_str_radix(&path[i + 1..i + 3], 16) {
                out.push(b);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

impl TextLines {
    /// The finding a line says, its file against `cwd`; `None` for any
    /// other line.
    pub fn read(&self, line: &str, cwd: &Path) -> Option<crate::messages::Diagnostic> {
        use crate::messages::{Diagnostic, Level, Span};
        let mut line = line.trim_end_matches(['\r', '\n']);
        let mut level = Level::Error;
        for prefix in self.prefixes {
            if let Some(rest) = line.strip_prefix(prefix) {
                if warns(prefix) {
                    level = Level::Warning;
                }
                line = rest;
                break;
            }
        }
        // The file ends at the first `.<extension>:`.
        let (file, rest) = self.extensions.iter().find_map(|ext| {
            let mark = format!(".{ext}:");
            let at = line.find(&mark)? + mark.len();
            Some((&line[..at - 1], &line[at..]))
        })?;
        if file.is_empty() || file.starts_with(char::is_whitespace) {
            return None;
        }
        let file = match file.strip_prefix("file://") {
            // `file:///C:/x` on Windows: the drive after the third slash.
            Some(path) if path.len() > 3 && path.as_bytes()[2] == b':' => {
                percent_decoded(&path[1..])
            }
            Some(path) => percent_decoded(path),
            None => file.to_string(),
        };
        // Windows: Maven writes a source's path `/C:/w/A.java` (its URI's
        // path): the drive after the slash, in the system's own form.
        let file = match file.as_bytes() {
            [b'/', drive, b':', b'/' | b'\\', ..]
                if cfg!(windows) && drive.is_ascii_alphabetic() =>
            {
                Path::new(&file[1..])
                    .components()
                    .collect::<PathBuf>()
                    .display()
                    .to_string()
            }
            _ => file,
        };
        let number = |text: &str| -> Option<(usize, usize)> {
            let digits = text.chars().take_while(char::is_ascii_digit).count();
            Some((text[..digits].parse().ok()?, digits))
        };
        let mut column = 1;
        let (line_no, message) = if let Some(inside) = rest.strip_prefix('[') {
            // Maven's `[<line>,<column>] <message>`.
            let (place, after) = inside.split_once(']')?;
            let (l, c) = place.split_once(',').unwrap_or((place, ""));
            column = c.trim().parse().unwrap_or(1);
            (l.trim().parse().ok()?, after.strip_prefix(' ')?)
        } else if let Some((line_no, digits)) = number(rest) {
            let mut rest = &rest[digits..];
            let mut with_column = false;
            if let Some(after) = rest.strip_prefix(':') {
                if let Some((c, d)) = number(after) {
                    column = c;
                    with_column = true;
                    rest = &after[d..];
                }
            }
            // After a column, a blank may stand for `: ` (Kotlin's).
            let message = rest
                .strip_prefix(": ")
                .or_else(|| rest.strip_prefix(' ').filter(|_| with_column))?;
            (line_no, message)
        } else {
            // `<file>: <message> @ line <line>, column <column>`.
            let message = rest.strip_prefix(' ')?;
            let at = message.rfind(" @ line ")?;
            let place = &message[at + " @ line ".len()..];
            let (l, c) = place.split_once(", column ").unwrap_or((place, ""));
            column = number(c).map_or(1, |(c, _)| c);
            (number(l.trim())?.0, message[..at].trim_end())
        };
        let mut message = message.trim();
        for (word, said) in [("error: ", Level::Error), ("warning: ", Level::Warning)] {
            if let Some(rest) = message.strip_prefix(word) {
                message = rest;
                level = said;
            }
        }
        if message.is_empty() || line_no == 0 {
            return None;
        }
        let path = if Path::new(&file).is_absolute() {
            PathBuf::from(&file)
        } else {
            cwd.join(&file)
        };
        Some(Diagnostic {
            message: message.to_string(),
            // Who says it and no code of its own (`go::`), as the
            // Problems tool reads a tool's lint's name (`tool::lint`).
            code: Some(format!("{}::", self.source)),
            level,
            spans: vec![Span {
                file_name: path.display().to_string(),
                byte_start: 0,
                byte_end: 0,
                line_start: line_no,
                line_end: line_no,
                column_start: column.max(1),
                column_end: column.max(1) + 1,
                is_primary: true,
                text: Vec::new(),
                label: None,
                suggested_replacement: None,
                suggestion_applicability: None,
                expansion: None,
            }],
            children: Vec::new(),
            rendered: None,
        })
    }
}

/// How a build tool runs tests under coverage.
#[derive(Clone, Copy, Debug)]
pub struct Coverer {
    /// What a coverage run passes on from a `run.json` row of the
    /// build tool's type; `None` when the row runs no tests.
    pub args: fn(&Value) -> Option<Vec<String>>,
    /// A coverage run of everything: what the tool calls it, and its
    /// arguments.
    pub all: (&'static str, &'static [&'static str]),
    /// Runs the tests under coverage in a project's root, building where
    /// the project builds ([`Project::output_dir`]). Blocking. The error
    /// is what the tool shows.
    pub run: CoverageRun,
}

/// What reading a manifest gives.
pub type Loaded = Result<Arc<dyn Project>, String>;

/// Whether the file name `name` is the manifest a build tool's row writes
/// as `manifest`: the same name, or, for one written `*.<extension>`, any
/// name ending so, whatever the case (a project file named after its
/// project). The language table's rule, `weep_lang::manifest_named`.
pub fn manifest_named(manifest: &str, name: &str) -> bool {
    match manifest.strip_prefix('*') {
        Some(end) if end.starts_with('.') && end.len() > 1 => {
            name.len() > end.len()
                && name.is_char_boundary(name.len() - end.len())
                && name[name.len() - end.len()..].eq_ignore_ascii_case(end)
        }
        _ => manifest == name,
    }
}

/// The manifests among a workspace's files, shallowest first and by path
/// within a depth, each once: the order they are read in, so that a
/// project's root is read before its members. `names` are the file names
/// that are manifests (or `*.<extension>`, [`manifest_named`]); `files`
/// are paths relative to the workspace's root.
pub fn discover<'a>(files: impl IntoIterator<Item = &'a str>, names: &[&str]) -> Vec<PathBuf> {
    let mut found: Vec<PathBuf> = files
        .into_iter()
        .map(Path::new)
        .filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| names.iter().any(|m| manifest_named(m, n)))
        })
        .map(Path::to_path_buf)
        .collect();
    found.sort_by(|a, b| {
        (a.components().count(), a.as_path()).cmp(&(b.components().count(), b.as_path()))
    });
    found.dedup();
    found
}

/// Reads the projects of `manifests` (absolute, in [`discover`]'s order)
/// with `load`: a manifest a project read before covers is skipped, and no
/// more than `limit` are read. What it gives: each read manifest with its
/// project or the error, and how many manifests were left unread for the
/// limit.
pub fn load_all(
    manifests: &[PathBuf],
    limit: usize,
    load: &dyn Fn(&Path) -> Loaded,
) -> (Vec<(PathBuf, Loaded)>, usize) {
    let mut read: Vec<(PathBuf, Loaded)> = Vec::new();
    let mut left = 0;
    for manifest in manifests {
        let covered = read.iter().any(|(_, loaded)| match loaded {
            Ok(project) => project.covers(manifest),
            Err(_) => false,
        });
        if covered {
            continue;
        }
        if read.len() >= limit {
            left += 1;
            continue;
        }
        let dir = manifest.parent().unwrap_or(Path::new(""));
        let loaded = load(dir);
        // Read from a member's folder, a build tool may answer with the
        // project above it, which an earlier manifest's error hid: once.
        let again = match &loaded {
            Ok(project) => read
                .iter()
                .any(|(_, l)| matches!(l, Ok(p) if p.root() == project.root())),
            Err(_) => false,
        };
        if !again {
            read.push((manifest.clone(), loaded));
        }
    }
    (read, left)
}

/// The project a file belongs to: the one with the innermost root holding
/// it. `roots` are the projects' roots.
pub fn project_of(file: &Path, roots: &[&Path]) -> Option<usize> {
    roots
        .iter()
        .enumerate()
        .filter(|(_, root)| file.starts_with(root))
        .max_by_key(|(_, root)| root.components().count())
        .map(|(ix, _)| ix)
}

/// A second build tool, small enough to live in tests (`docs/roadmap.md`,
/// M12: the common shape has two users): a manifest of named scripts,
/// `scripts.json`, as `{"name": "site", "version": "1.0.0", "scripts":
/// {"build": "make site"}, "members": ["docs"]}`. No features, no target
/// kinds, no debugging; a script runs as a `command` row.
#[cfg(test)]
pub(crate) mod scripts {
    use super::*;

    #[derive(Debug)]
    pub struct Scripts {
        root: PathBuf,
        name: String,
        version: String,
        scripts: Vec<(String, String)>,
        members: Vec<String>,
    }

    pub fn load(dir: &Path) -> Loaded {
        let text = std::fs::read_to_string(dir.join("scripts.json"))
            .map_err(|e| format!("scripts.json: {e}"))?;
        let v: Value = serde_json::from_str(&text).map_err(|e| format!("scripts.json: {e}"))?;
        let word = |key: &str| v.get(key).and_then(Value::as_str).unwrap_or("").to_string();
        Ok(Arc::new(Scripts {
            root: dir.to_path_buf(),
            name: word("name"),
            version: word("version"),
            scripts: v
                .get("scripts")
                .and_then(Value::as_object)
                .into_iter()
                .flatten()
                .map(|(k, line)| (k.clone(), line.as_str().unwrap_or("").to_string()))
                .collect(),
            members: v
                .get("members")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(|m| m.as_str().map(str::to_string))
                .collect(),
        }))
    }

    impl Project for Scripts {
        fn root(&self) -> &Path {
            &self.root
        }

        fn covers(&self, manifest: &Path) -> bool {
            manifest == self.root.join("scripts.json")
                || self
                    .members
                    .iter()
                    .any(|m| manifest == self.root.join(m).join("scripts.json"))
        }

        fn tree(&self, _: &Choices) -> Vec<Node> {
            vec![Node {
                id: self.name.clone(),
                label: self.name.clone(),
                note: self.version.clone(),
                icon: Some(Icon::Unit),
                children: self
                    .scripts
                    .iter()
                    .map(|(name, line)| Node {
                        id: format!("script:{name}"),
                        label: name.clone(),
                        note: line.clone(),
                        icon: Some(Icon::Script),
                        actions: vec![Action {
                            id: "run".into(),
                            kind: ActionKind::Run,
                            label: format!("Run '{name}'"),
                        }],
                        ..Node::default()
                    })
                    .collect(),
                ..Node::default()
            }]
        }

        fn launch(&self, _: &Choices, node: &str, action: &str) -> Option<Launch> {
            let name = node.strip_prefix("script:")?;
            let (_, line) = self.scripts.iter().find(|(n, _)| n == name)?;
            (action == "run").then(|| Launch {
                row: serde_json::json!({
                    "name": name,
                    "type": "command",
                    "program": "sh",
                    "args": ["-c", line],
                    "workingDir": self.root.display().to_string(),
                }),
                debug: false,
            })
        }
    }

    pub const WORDS: Words = Words {
        name: Cow::Borrowed("Scripts"),
        icon: Cow::Borrowed("weep/console"),
        glyph: Cow::Borrowed("$"),
        units: Cow::Borrowed("Projects"),
        options: Cow::Borrowed("More"),
        empty: Cow::Borrowed("Open a folder with a scripts.json to see its scripts"),
        failed: Cow::Borrowed("scripts.json was not read"),
        loading: Cow::Borrowed("Reading the scripts…"),
        refused: Cow::Borrowed("Not changed"),
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_text_line_is_a_file_a_place_and_a_message() {
        let lines = TextLines {
            source: "tool",
            prefixes: &["vet: "],
            extensions: &["x"],
            reads: |_, _| true,
        };
        let cwd = Path::new("/w/m");
        let d = lines
            .read("./a.x:2:14: declared and not used: v", cwd)
            .unwrap();
        assert_eq!(d.message, "declared and not used: v");
        assert_eq!(d.code.as_deref(), Some("tool::"));
        let span = &d.spans[0];
        assert_eq!(Path::new(&span.file_name), cwd.join("./a.x"));
        assert_eq!((span.line_start, span.column_start), (2, 14));
        let d = lines.read("vet: sub/b.x:7: odd: thing", cwd).unwrap();
        assert_eq!(d.message, "odd: thing");
        assert_eq!((d.spans[0].line_start, d.spans[0].column_start), (7, 1));
        let d = lines.read("/abs/c d.x:3:1: m\n", cwd).unwrap();
        assert_eq!(d.spans[0].file_name, "/abs/c d.x");
        for other in [
            "# example.com/m",
            "a.y:1:2: another tool's",
            "a.x:: nothing",
            "a.x:1:2:",
            "    a.x:1:2: indented output",
            "ok  \texample.com/m\t0.01s",
        ] {
            assert!(lines.read(other, cwd).is_none(), "{other}");
        }
    }

    /// The forms the Java and Kotlin pack's build tools print (rung 5),
    /// each as captured from Gradle 8.14.4, Maven 3.9.12, `javac` 21 and
    /// `kotlinc` 2.3.21.
    #[test]
    fn the_jvm_compilers_and_build_tools_lines() {
        use crate::messages::Level;
        let lines = TextLines {
            source: "tool",
            prefixes: &[
                "e: ",
                "w: ",
                "[ERROR] ",
                "[WARNING] ",
                "[FATAL] Non-parseable POM ",
            ],
            extensions: &["java", "kt", "kts", "xml"],
            reads: |_, _| true,
        };
        let cwd = Path::new("/w");
        let place = |d: &crate::messages::Diagnostic| {
            let s = &d.spans[0];
            (s.file_name.clone(), s.line_start, s.column_start)
        };
        // javac (and Gradle's compileJava): the level in the message.
        let d = lines
            .read("/w/app/src/main/java/demo/App.java:5: error: incompatible types: String cannot be converted to int", cwd)
            .unwrap();
        assert_eq!(
            d.message,
            "incompatible types: String cannot be converted to int"
        );
        assert_eq!(d.level, Level::Error);
        assert_eq!(
            place(&d),
            ("/w/app/src/main/java/demo/App.java".into(), 5, 1)
        );
        let d = lines
            .read(
                "App.java:6: warning: [deprecation] Date(int,int,int) in Date has been deprecated",
                cwd,
            )
            .unwrap();
        assert_eq!(
            (d.level, d.message.as_str()),
            (
                Level::Warning,
                "[deprecation] Date(int,int,int) in Date has been deprecated"
            )
        );
        // kotlinc alone, and Kotlin under Gradle: a URI, a blank.
        let d = lines
            .read("Main.kt:2:16: error: initializer type mismatch", cwd)
            .unwrap();
        let joined = cwd.join("Main.kt").display().to_string();
        assert_eq!(place(&d), (joined, 2, 16));
        let d = lines
            .read(
                "e: file:///w/src/main/kotlin/My%20App.kt:3:5 Unresolved reference 'x'.",
                cwd,
            )
            .unwrap();
        assert_eq!(place(&d), ("/w/src/main/kotlin/My App.kt".into(), 3, 5));
        assert_eq!(
            (d.level, d.message.as_str()),
            (Level::Error, "Unresolved reference 'x'.")
        );
        let d = lines
            .read("w: file:///w/A.kt:4:9 Variable 'y' is never used", cwd)
            .unwrap();
        assert_eq!(d.level, Level::Warning);
        let d = lines
            .read(
                "e: file:///w/build.gradle.kts:2:1: Unresolved reference: foo",
                cwd,
            )
            .unwrap();
        assert_eq!(
            (place(&d).1, d.message.as_str()),
            (2, "Unresolved reference: foo")
        );
        // Maven's compiler plugin and its model reader.
        let d = lines
            .read("[ERROR] /w/app/src/main/java/demo/App.java:[4,13] incompatible types: java.lang.String cannot be converted to int", cwd)
            .unwrap();
        assert_eq!(
            place(&d),
            ("/w/app/src/main/java/demo/App.java".into(), 4, 13)
        );
        assert_eq!(
            d.message,
            "incompatible types: java.lang.String cannot be converted to int"
        );
        let d = lines
            .read("[WARNING] /w/A.java:[6,30] Date(int,int,int) in java.util.Date has been deprecated", cwd)
            .unwrap();
        assert_eq!(d.level, Level::Warning);
        let d = lines
            .read("[FATAL] Non-parseable POM /w/core/pom.xml: Unrecognised tag: 'foo' (position: START_TAG seen ...</artifactId><foo>... @5:37)  @ line 5, column 37", cwd)
            .unwrap();
        assert_eq!(place(&d), ("/w/core/pom.xml".into(), 5, 37));
        assert!(
            d.message.starts_with("Unrecognised tag: 'foo'"),
            "{}",
            d.message
        );
        for other in [
            "Note: /w/App.java uses or overrides a deprecated API.",
            "        int x = \"no\";",
            "  /w/App.java:5: error: indented repeat",
            "\tat demo.App.main(App.java:12)",
            "[ERROR]     Non-parseable POM /w/pom.xml: x @ line 1, column 1",
            "Build file '/w/build.gradle' line: 2",
            "A.java:5 no colon nor column",
        ] {
            assert!(lines.read(other, cwd).is_none(), "{other}");
        }
    }

    #[test]
    fn manifests_are_read_from_the_root_down() {
        let files = [
            "crates/b/Cargo.toml",
            "README.md",
            "Cargo.toml",
            "crates/a/Cargo.toml",
            "web/package.json",
            "crates/a/src/Cargo.toml.rs",
            "fixtures/deep/one/Cargo.toml",
            "Cargo.toml",
        ];
        let found = discover(files, &["Cargo.toml"]);
        let found: Vec<&str> = found.iter().map(|p| p.to_str().unwrap()).collect();
        assert_eq!(
            found,
            [
                "Cargo.toml",
                "crates/a/Cargo.toml",
                "crates/b/Cargo.toml",
                "fixtures/deep/one/Cargo.toml"
            ]
        );
        assert!(discover(files, &["go.mod"]).is_empty());
        // A manifest named after its project: any file of the extension.
        let named = [
            "App.sln",
            "src/App/App.csproj",
            "src/App/App.csproj.user",
            "x/.csproj",
        ];
        let found = discover(named, &["*.sln", "*.csproj"]);
        let found: Vec<&str> = found.iter().map(|p| p.to_str().unwrap()).collect();
        assert_eq!(found, ["App.sln", "src/App/App.csproj"]);
        assert!(
            manifest_named("*.SLN", "a.sln")
                && !manifest_named("*", "a")
                && !manifest_named("*.", "a.")
        );
        assert_eq!(
            discover(files, &["package.json", "Cargo.toml"]).len(),
            5,
            "a tool with two manifest names"
        );
    }

    #[test]
    fn a_file_is_of_the_innermost_project() {
        let roots = [Path::new("/w"), Path::new("/w/web"), Path::new("/x")];
        assert_eq!(project_of(Path::new("/w/src/a.rs"), &roots), Some(0));
        assert_eq!(project_of(Path::new("/w/web/src/a.ts"), &roots), Some(1));
        assert_eq!(project_of(Path::new("/y/a"), &roots), None);
        assert_eq!(project_of(Path::new("/w"), &[]), None);
    }

    /// The second user: a manifest of scripts read into the same tree, its
    /// members covered, its scripts started as `command` rows.
    #[test]
    fn a_manifest_of_scripts_is_a_project_too() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        std::fs::write(
            root.join("scripts.json"),
            r#"{"name": "site", "version": "1.0.0", "members": ["docs"],
                "scripts": {"build": "make site", "test": "make check"}}"#,
        )
        .unwrap();
        for (folder, name) in [("docs", "docs"), ("tools/gen", "gen")] {
            std::fs::create_dir_all(root.join(folder)).unwrap();
            std::fs::write(
                root.join(folder).join("scripts.json"),
                format!(r#"{{"name": "{name}", "scripts": {{"run": "./{name}"}}}}"#),
            )
            .unwrap();
        }
        std::fs::create_dir_all(root.join("broken")).unwrap();
        std::fs::write(root.join("broken/scripts.json"), "{").unwrap();
        let files = [
            "tools/gen/scripts.json",
            "docs/scripts.json",
            "scripts.json",
            "broken/scripts.json",
            "docs/index.md",
        ];
        let manifests: Vec<PathBuf> = discover(files, &["scripts.json"])
            .iter()
            .map(|m| root.join(m))
            .collect();
        let (read, left) = load_all(&manifests, 8, &scripts::load);
        assert_eq!(left, 0);
        // The root's, the broken one's error, and the one no project
        // covers; `docs` is the root's member.
        let names: Vec<String> = read
            .iter()
            .map(|(_, l)| match l {
                Ok(p) => p.tree(&Value::Null)[0].label.clone(),
                Err(e) => e.split(':').next().unwrap().to_string(),
            })
            .collect();
        assert_eq!(names, ["site", "scripts.json", "gen"]);

        let site = read[0].1.as_ref().unwrap();
        let tree = site.tree(&Value::Null);
        assert_eq!(tree.len(), 1);
        assert_eq!(
            (tree[0].note.as_str(), tree[0].icon),
            ("1.0.0", Some(Icon::Unit))
        );
        let rows: Vec<(&str, &str)> = tree[0]
            .children
            .iter()
            .map(|n| (n.label.as_str(), n.note.as_str()))
            .collect();
        assert_eq!(rows, [("build", "make site"), ("test", "make check")]);
        // No check boxes, no presets, nothing written to the settings.
        assert!(tree[0].children.iter().all(|n| n.check.is_none()));
        assert!(site.presets().is_empty() && site.settings(&Value::Null).is_empty());
        assert!(site.toggle(&mut Value::Null, "script:build").is_err());
        let build = find(&tree, "script:build").unwrap();
        assert_eq!(
            build.primary().map(|a| a.label.as_str()),
            Some("Run 'build'")
        );
        assert!(build.action(ActionKind::Debug).is_none());
        let launch = site.launch(&Value::Null, "script:build", "run").unwrap();
        assert_eq!(launch.row["type"], "command");
        assert_eq!(launch.row["args"][1], "make site");
        assert!(!launch.debug);
        assert!(site.launch(&Value::Null, "script:build", "debug").is_none());
        assert!(site.launch(&Value::Null, "site", "run").is_none());
        assert_eq!(scripts::WORDS.name, "Scripts");

        // The limit: the rest is counted, not read.
        let (read, left) = load_all(&manifests, 1, &scripts::load);
        assert_eq!((read.len(), left), (1, 2));
    }
}
