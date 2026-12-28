//! WEEP's own run.json type `weep.jig`: a recipe as a run configuration.
//!
//! ```json
//! { "type": "weep.jig", "name": "jig db::migrate", "file": "jigfile",
//!   "recipe": "db::migrate", "args": ["prod", "--dry-run"] }
//! ```
//!
//! `file` is the root jigfile, relative to the workspace's root; without
//! it jig looks for one from `workingDir` upward. `recipe` is the recipe's
//! path as `jig` takes it, `args` what follows it. `yes` answers a
//! `[confirm]` recipe's question in advance; without it WEEP asks at each
//! start. `workingDir` is by default the jigfile's folder: jig runs a
//! recipe in its own file's folder whatever this is, but for a `[no-cd]`
//! one, and reads the paths among the arguments from here. The rest are
//! the fields every type shares.

use crate::read::{self, Jigfile, Recipe};
use serde_json::{json, Value};
use std::path::{Component, Path, PathBuf};

pub const TYPE: &str = "weep.jig";

/// No more jigfiles than this offer their recipes (the build tool's tool
/// reads as many).
const OFFER_LIMIT: usize = 8;

pub fn is_row(kind: &str) -> bool {
    kind == TYPE
}

/// A row's own fields, variables already expanded.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Fields {
    pub file: Option<String>,
    pub recipe: Option<String>,
    pub args: Vec<String>,
    pub yes: bool,
    pub working_dir: Option<String>,
}

/// The command line a row makes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    pub program: String,
    pub args: Vec<String>,
    /// Where it runs when the row names no `workingDir`.
    pub dir: Option<PathBuf>,
}

/// `path` with its `.` and `..` read off its text.
fn normal(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for part in path.components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            part => out.push(part),
        }
    }
    out
}

impl Fields {
    /// The root jigfile the row names.
    fn named(&self, root: &Path) -> Option<PathBuf> {
        let file = self.file.as_deref().filter(|f| !f.is_empty())?;
        Some(normal(&root.join(file)))
    }

    fn dir(&self, root: &Path) -> PathBuf {
        match self.working_dir.as_deref().filter(|d| !d.is_empty()) {
            Some(dir) => normal(&root.join(dir)),
            None => self
                .named(root)
                .and_then(|f| f.parent().map(Path::to_path_buf))
                .unwrap_or_else(|| root.to_path_buf()),
        }
    }

    /// The recipe's names, none of which can be read as an option of
    /// jig's own.
    fn recipe(&self) -> Result<Vec<String>, String> {
        let recipe = self.recipe.as_deref().unwrap_or("");
        if recipe.is_empty() {
            return Err("A weep.jig row needs \"recipe\": the recipe's name".into());
        }
        let names: Vec<String> = recipe.split("::").map(str::to_string).collect();
        let named = |n: &String| {
            n.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
                && n.chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
        };
        if names.iter().all(named) {
            Ok(names)
        } else {
            Err(format!("\"{recipe}\" is not a recipe's name"))
        }
    }

    /// The `jig` command line. `--file` is left out where jig finds the
    /// same file by itself.
    pub fn line(&self, root: &Path) -> Result<Line, String> {
        let recipe = self.recipe()?.join("::");
        let dir = self.dir(root);
        let mut args = Vec::new();
        if self.yes {
            args.push("--yes".to_string());
        }
        if let Some(file) = self.named(root) {
            if read::find_jigfile(&dir).as_ref() != Some(&file) {
                args.push("--file".to_string());
                args.push(file.display().to_string());
            }
        }
        args.push(recipe);
        args.extend(self.args.iter().cloned());
        Ok(Line {
            program: "jig".into(),
            args,
            dir: Some(dir),
        })
    }

    /// What must be known before the row runs: jig cannot ask in a run
    /// tab, which is no terminal. Reads the jigfile; `None` too where that
    /// or the recipe is not there, for jig to say so.
    pub fn asks(&self, root: &Path) -> Option<Ask> {
        let path = self.recipe().ok()?;
        let file = self
            .named(root)
            .or_else(|| read::find_jigfile(&self.dir(root)))?;
        let jigfile = Jigfile::read(&file).ok()?;
        let (_, recipe) = jigfile.root.recipe(&path)?;
        if self.args.is_empty() && recipe.params.iter().any(|p| p.required) {
            return Some(Ask::Arguments {
                usage: usage(&path.join("::"), recipe),
                needs: needs(recipe),
            });
        }
        if self.yes {
            return None;
        }
        Some(Ask::Confirm {
            question: jigfile.confirms(&path)?,
        })
    }
}

/// What a start asks the user first.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Ask {
    /// The recipe's arguments: its usage line, and what is missing.
    Arguments { usage: String, needs: String },
    /// Whether to run it at all: its question where that is plain text.
    Confirm { question: Option<String> },
}

/// `jig deploy <env: dev|prod> [--dry-run]`, what must be given first.
fn usage(path: &str, recipe: &Recipe) -> String {
    let (required, rest): (Vec<_>, Vec<_>) = recipe.params.iter().partition(|p| p.required);
    let words = required.into_iter().chain(rest).map(|p| p.usage());
    std::iter::once(format!("jig {path}"))
        .chain(words)
        .collect::<Vec<_>>()
        .join(" ")
}

/// "hello needs name and --to".
fn needs(recipe: &Recipe) -> String {
    let names: Vec<&str> = recipe
        .params
        .iter()
        .filter(|p| p.required)
        .map(|p| p.name.as_str())
        .collect();
    let list = match names.as_slice() {
        [first @ .., last] if !first.is_empty() => format!("{} and {last}", first.join(", ")),
        names => names.concat(),
    };
    format!("{} needs {list}", recipe.name)
}

/// A path as a row names it: relative to the root with `/` where it is
/// inside, else whole.
fn field(path: &Path, root: &Path) -> String {
    match path.strip_prefix(root) {
        Ok(rel) => rel
            .components()
            .map(|c| c.as_os_str().to_string_lossy())
            .collect::<Vec<_>>()
            .join("/"),
        Err(_) => path.display().to_string(),
    }
}

/// The row that runs the recipe at `path` of the root jigfile `file`,
/// named by its command line, with the jigfile's folder where that is not
/// the workspace's own.
pub fn row(file: &Path, root: &Path, path: &[String]) -> Value {
    let recipe = path.join("::");
    let dir = file.parent().map(|d| field(d, root)).unwrap_or_default();
    let name = if dir.is_empty() {
        format!("jig {recipe}")
    } else {
        format!("jig {recipe} ({dir})")
    };
    json!({"type": TYPE, "name": name, "file": field(file, root), "recipe": recipe})
}

/// A row for each recipe `jig --list` lists, of the root jigfiles among
/// the workspace's `files` (relative paths) that no other's module is,
/// but those `existing` rows (run.json's names and fields) already run.
/// Reads the jigfiles.
pub fn offered_rows(root: &Path, files: &[&str], existing: &[(String, Fields)]) -> Vec<Value> {
    let own = read::jigfile_in(root).and_then(|p| Some(p.file_name()?.to_str()?.to_string()));
    let all = files.iter().copied().chain(own.as_deref());
    let mut read_files: Vec<PathBuf> = Vec::new();
    let mut read_roots = 0;
    let mut out = Vec::new();
    for rel in weep_cargo::build::discover(all, &read::NAMES) {
        let path = root.join(rel);
        let real = path.canonicalize().unwrap_or_else(|_| path.clone());
        // One `jig` in the folder would take another file for.
        let first = path.parent().and_then(read::jigfile_in);
        if read_files.contains(&real) || first.as_ref() != Some(&path) {
            continue;
        }
        if read_roots == OFFER_LIMIT {
            break;
        }
        let Ok(jigfile) = Jigfile::read(&path) else {
            continue;
        };
        read_roots += 1;
        crate::project::listed(&jigfile.root, &mut |module, recipe| {
            let mut names = module.path.clone();
            names.push(recipe.name.clone());
            let row = row(&path, root, &names);
            let taken = existing.iter().any(|(name, fields)| {
                row["name"] == name.as_str()
                    || fields.named(root).as_ref() == Some(&path)
                        && fields.recipe.as_deref() == row["recipe"].as_str()
            });
            if !taken {
                out.push(row);
            }
        });
        read_files.extend(jigfile.files.into_iter().map(|(file, _)| file));
    }
    out
}
