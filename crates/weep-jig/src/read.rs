//! A jigfile as text: its recipes, and the files it reaches through `mod`
//! and `import`, found where jig's own loader finds them (its
//! `crates/jig-engine/src/load.rs`). Nothing is evaluated: a value that is
//! no plain string (a group named by a variable) is as if it were absent.

use std::io::Read;
use std::ops::Range;
use std::path::{Path, PathBuf};
use tree_sitter::Node;

/// The names a root jigfile may have, in jig's order.
pub const NAMES: [&str; 3] = ["jigfile", "Jigfile", ".jigfile"];

/// No more files than this are read for one root, and no more of one (both
/// estimates: a file reached twice is read twice, as jig reads it).
const FILE_LIMIT: usize = 200;
const SIZE_LIMIT: u64 = 1 << 20;

/// A recipe's parameter.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Param {
    /// `env`, or `--replicas` for an option.
    pub name: String,
    pub option: bool,
    /// The values listed (`"dev" | "prod"`).
    pub values: Vec<String>,
    /// An option that takes no value.
    pub flag: bool,
    pub list: bool,
    /// The caller must give it.
    pub required: bool,
}

impl Param {
    /// As a usage line has it: `<env: dev|prod>`, `[files]...`,
    /// `--to <value>`, `[--release]`.
    pub fn usage(&self) -> String {
        let values = self.values.join("|");
        let word = match (self.option, self.flag) {
            (true, true) => self.name.clone(),
            (true, false) if values.is_empty() => format!("{} <value>", self.name),
            (true, false) => format!("{} <{values}>", self.name),
            _ if values.is_empty() => self.name.clone(),
            _ => format!("{}: {values}", self.name),
        };
        let word = match (self.required, self.option) {
            (true, true) => word,
            (true, false) => format!("<{word}>"),
            (false, _) => format!("[{word}]"),
        };
        let more = if self.list { "..." } else { "" };
        format!("{word}{more}")
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Recipe {
    pub name: String,
    /// The chars of its name in its file's text.
    pub name_range: Range<usize>,
    /// The first line of its doc.
    pub summary: Option<String>,
    pub group: Option<String>,
    pub private: bool,
    /// `[default]`: what its module's bare name runs.
    pub default: bool,
    /// Every alias, the private ones too.
    pub aliases: Vec<String>,
    pub params: Vec<Param>,
    /// The recipes it runs first, each a path from its module.
    pub dependencies: Vec<Vec<String>>,
    /// `[confirm]`, with its question where that is plain text.
    pub confirm: Option<Option<String>>,
    /// The file it is written in.
    pub file: PathBuf,
}

/// A module: its own file and what that imports.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Module {
    pub name: String,
    /// The names from the root down to it; empty for the root.
    pub path: Vec<String>,
    pub file: PathBuf,
    pub summary: Option<String>,
    pub group: Option<String>,
    pub private: bool,
    pub recipes: Vec<Recipe>,
    pub modules: Vec<Module>,
}

impl Module {
    /// The recipe a command line's path names: by its name or an alias,
    /// or a module's default one. With the module it is in.
    pub fn recipe(&self, path: &[String]) -> Option<(&Module, &Recipe)> {
        let child = |name: &String| self.modules.iter().find(|m| m.name == *name);
        match path {
            [] => Some((self, self.recipes.iter().find(|r| r.default)?)),
            [name] => match self
                .recipes
                .iter()
                .find(|r| r.name == *name || r.aliases.contains(name))
            {
                Some(recipe) => Some((self, recipe)),
                None => child(name)?.recipe(&[]),
            },
            [name, rest @ ..] => child(name)?.recipe(rest),
        }
    }
}

/// A root jigfile with all it reaches.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Jigfile {
    pub path: PathBuf,
    pub root: Module,
    /// Every file read, links resolved, with the path of the module its
    /// recipes are in.
    pub files: Vec<(PathBuf, Vec<String>)>,
    /// The modules and imports with no file, as written: jig refuses the
    /// whole jigfile for one.
    pub missing: Vec<String>,
}

/// The file jig takes as the root one in `dir`.
pub fn jigfile_in(dir: &Path) -> Option<PathBuf> {
    NAMES
        .iter()
        .map(|name| dir.join(name))
        .find(|p| p.is_file() && spelled(dir, p))
}

/// Whether the entry of `dir` is spelled as `path`'s name: a file system
/// that ignores case finds `Jigfile` as `jigfile` too, and jig does not.
fn spelled(dir: &Path, path: &Path) -> bool {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return true;
    };
    entries
        .flatten()
        .any(|e| Some(e.file_name().as_os_str()) == path.file_name())
}

/// The root jigfile jig finds from the folder `dir`: there or in the
/// nearest folder above.
pub fn find_jigfile(dir: &Path) -> Option<PathBuf> {
    dir.ancestors().find_map(jigfile_in)
}

/// Whether the file is named as a root jigfile is.
pub fn is_root(path: &Path) -> bool {
    path.file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| NAMES.contains(&n))
}

/// The root jigfile a file's recipes run under and the path of the module
/// they are in: a root itself; for a module's file the nearest root above
/// it that reaches it; else the file as a root of its own (`jig --lsp`'s
/// rule).
pub fn root_of(path: &Path) -> (PathBuf, Vec<String>) {
    let own = || (path.to_path_buf(), Vec::new());
    if is_root(path) {
        return own();
    }
    let Some(root) = path.parent().and_then(find_jigfile) else {
        return own();
    };
    let wanted = canonical(path);
    Jigfile::read(&root)
        .ok()
        .and_then(|j| j.files.into_iter().find(|(file, _)| *file == wanted))
        .map_or_else(own, |(_, module)| (root, module))
}

fn canonical(path: &Path) -> PathBuf {
    path.canonicalize().unwrap_or_else(|_| path.to_path_buf())
}

fn read_text(path: &Path) -> Result<String, String> {
    let said = |e: std::io::Error| format!("{}: {e}", path.display());
    // A pipe or a device would not end.
    if !path.is_file() {
        return Err(format!("{}: not a file", path.display()));
    }
    let file = std::fs::File::open(path).map_err(said)?;
    let mut text = String::new();
    file.take(SIZE_LIMIT)
        .read_to_string(&mut text)
        .map_err(said)?;
    Ok(text)
}

impl Jigfile {
    /// Reads the root jigfile at `path` and what it reaches.
    pub fn read(path: &Path) -> Result<Jigfile, String> {
        let text = read_text(path)?;
        let mut reader = Reader::default();
        let root = Module {
            file: path.to_path_buf(),
            ..Module::default()
        };
        let root = reader.module(root, &text);
        Ok(Jigfile {
            path: path.to_path_buf(),
            root,
            files: reader.files,
            missing: reader.missing,
        })
    }

    /// The recipe's question, or the first one of the recipes it runs
    /// first: jig asks each before it runs, all answered by `--yes`.
    pub fn confirms(&self, path: &[String]) -> Option<Option<String>> {
        let mut seen: Vec<(&Path, &str)> = Vec::new();
        let mut next = vec![self.root.recipe(path)?];
        while let Some((module, recipe)) = next.pop() {
            let key = (recipe.file.as_path(), recipe.name.as_str());
            if seen.contains(&key) {
                continue;
            }
            seen.push(key);
            if let Some(question) = &recipe.confirm {
                return Some(question.clone());
            }
            next.extend(
                recipe
                    .dependencies
                    .iter()
                    .rev()
                    .filter_map(|d| module.recipe(d)),
            );
        }
        None
    }
}

#[derive(Default)]
struct Reader {
    files: Vec<(PathBuf, Vec<String>)>,
    missing: Vec<String>,
    /// The files being read, outermost first: one that leads back to
    /// itself is not read again.
    active: Vec<PathBuf>,
}

impl Reader {
    /// `module` with the items of its file's `text`.
    fn module(&mut self, mut module: Module, text: &str) -> Module {
        let file = module.file.clone();
        let mut aliases = Vec::new();
        self.file(&mut module, &mut aliases, &file, text);
        // An alias names a recipe of its module, which may stand after it
        // or in another file of the module's.
        for (name, target) in aliases {
            if let Some(recipe) = module.recipes.iter_mut().find(|r| r.name == target) {
                recipe.aliases.push(name);
            }
        }
        module
    }

    /// Adds the items of one file to `module`.
    fn file(
        &mut self,
        module: &mut Module,
        aliases: &mut Vec<(String, String)>,
        file: &Path,
        text: &str,
    ) {
        let real = canonical(file);
        self.files.push((real.clone(), module.path.clone()));
        self.active.push(real);
        let dir = file.parent().unwrap_or(Path::new(""));
        for item in items(text) {
            match item {
                Item::Recipe(mut recipe) => {
                    recipe.file = file.to_path_buf();
                    // jig refuses a second one of the name.
                    if !module.recipes.iter().any(|r| r.name == recipe.name) {
                        module.recipes.push(recipe);
                    }
                }
                Item::Alias { name, target } => aliases.push((name, target)),
                Item::Import(path) => {
                    let at = dir.join(&path);
                    if let Some(text) = self.next(&at, &format!("import \"{path}\"")) {
                        self.file(module, aliases, &at, &text);
                    }
                }
                Item::Module { mut decl, path } => {
                    let candidates = match &path {
                        Some(path) => {
                            let given = dir.join(path);
                            if given.is_dir() {
                                vec![given.join("mod.jig"), given.join("jigfile")]
                            } else {
                                vec![given]
                            }
                        }
                        None => vec![
                            dir.join(format!("{}.jig", decl.name)),
                            dir.join(&decl.name).join("mod.jig"),
                            dir.join(&decl.name).join("jigfile"),
                        ],
                    };
                    let at = candidates
                        .iter()
                        .find(|c| c.is_file())
                        .unwrap_or(&candidates[0])
                        .clone();
                    if let Some(text) = self.next(&at, &format!("mod {}", decl.name)) {
                        decl.path = module.path.clone();
                        decl.path.push(decl.name.clone());
                        decl.file = at;
                        let child = self.module(decl, &text);
                        module.modules.push(child);
                    }
                }
            }
        }
        self.active.pop();
    }

    /// The text of a file another names, unless it leads back to itself or
    /// too many were read; one that is not there is noted.
    fn next(&mut self, path: &Path, what: &str) -> Option<String> {
        if self.files.len() >= FILE_LIMIT || self.active.contains(&canonical(path)) {
            return None;
        }
        let text = read_text(path).ok();
        if text.is_none() {
            self.missing.push(what.to_string());
        }
        text
    }
}

enum Item {
    Recipe(Recipe),
    Alias { name: String, target: String },
    Import(String),
    Module { decl: Module, path: Option<String> },
}

/// The recipes written in a jigfile's own text, in order.
pub fn recipes(text: &str) -> Vec<Recipe> {
    items(text)
        .into_iter()
        .filter_map(|item| match item {
            Item::Recipe(recipe) => Some(recipe),
            _ => None,
        })
        .collect()
}

fn items(text: &str) -> Vec<Item> {
    let mut parser = tree_sitter::Parser::new();
    if parser
        .set_language(&tree_sitter_jig::LANGUAGE.into())
        .is_err()
    {
        return Vec::new();
    }
    let Some(tree) = parser.parse(text, None) else {
        return Vec::new();
    };
    let lines: Vec<&str> = text.lines().collect();
    // Bytes to chars, once along the text: the items come in its order.
    let mut at = (0, 0);
    let mut chars = |byte: usize| {
        at.1 += text[at.0..byte].chars().count();
        at.0 = byte;
        at.1
    };
    let mut out = Vec::new();
    let mut cursor = tree.root_node().walk();
    for node in tree.root_node().named_children(&mut cursor) {
        let name = node.child_by_field_name("name");
        let word = name.map(|n| word(n, text)).unwrap_or_default();
        if node.kind() != "import" && word.is_empty() {
            continue;
        }
        match node.kind() {
            "recipe" => {
                let name = name.unwrap_or(node);
                let attributes = Attributes::of(node, text);
                let start = chars(name.start_byte());
                out.push(Item::Recipe(Recipe {
                    name: word,
                    name_range: start..chars(name.end_byte()),
                    summary: attributes.doc.or_else(|| comment_above(node, &lines)),
                    group: attributes.group,
                    private: attributes.private,
                    default: attributes.default,
                    params: params(node, text),
                    dependencies: dependencies(node, text),
                    confirm: attributes.confirm,
                    ..Recipe::default()
                }));
            }
            "alias" => {
                if let Some(target) = node.child_by_field_name("target") {
                    out.push(Item::Alias {
                        name: word,
                        target: self::word(target, text),
                    });
                }
            }
            "import" => {
                let named = node
                    .child_by_field_name("path")
                    .and_then(|p| string(p, text));
                out.extend(named.map(Item::Import));
            }
            "module" => {
                let attributes = Attributes::of(node, text);
                let given = node.child_by_field_name("path");
                let path = given.and_then(|p| string(p, text));
                if given.is_some() && path.is_none() {
                    continue;
                }
                out.push(Item::Module {
                    decl: Module {
                        name: word,
                        summary: attributes.doc.or_else(|| comment_above(node, &lines)),
                        group: attributes.group,
                        private: attributes.private,
                        ..Module::default()
                    },
                    path,
                });
            }
            _ => {}
        }
    }
    out
}

fn word(node: Node<'_>, text: &str) -> String {
    text[node.byte_range()].to_string()
}

/// `db::migrate`'s names.
fn path(node: Node<'_>, text: &str) -> Vec<String> {
    let mut cursor = node.walk();
    node.named_children(&mut cursor)
        .filter(|n| n.kind() == "identifier")
        .map(|n| word(n, text))
        .collect()
}

/// A string's text, where nothing in it is to be evaluated.
fn string(node: Node<'_>, text: &str) -> Option<String> {
    match node.kind() {
        "raw_string" => Some(word(node, text).trim_matches('\'').to_string()),
        "string" => {
            let mut out = String::new();
            let mut cursor = node.walk();
            for part in node.named_children(&mut cursor) {
                let part_text = &text[part.byte_range()];
                match part.kind() {
                    "string_content" => out.push_str(part_text),
                    "escape_sequence" => match part_text.chars().nth(1)? {
                        'n' => out.push('\n'),
                        't' => out.push('\t'),
                        'r' => out.push('\r'),
                        '\r' | '\n' => {}
                        c => out.push(c),
                    },
                    _ => return None,
                }
            }
            Some(out)
        }
        _ => None,
    }
}

fn first_line(text: &str) -> Option<String> {
    let line = text.lines().next()?.trim();
    (!line.is_empty()).then(|| line.to_string())
}

/// The first line of the comment lines directly above an item.
fn comment_above(node: Node<'_>, lines: &[&str]) -> Option<String> {
    let row = node.start_position().row.min(lines.len());
    let above = lines[..row]
        .iter()
        .rev()
        .take_while(|l| l.starts_with('#'))
        .last()?;
    first_line(&above[1..])
}

#[derive(Default)]
struct Attributes {
    doc: Option<String>,
    group: Option<String>,
    private: bool,
    default: bool,
    confirm: Option<Option<String>>,
}

impl Attributes {
    fn of(node: Node<'_>, text: &str) -> Attributes {
        let mut out = Attributes::default();
        let mut outer = node.walk();
        for list in node
            .named_children(&mut outer)
            .filter(|n| n.kind() == "attributes")
        {
            let mut inner = list.walk();
            for attribute in list
                .named_children(&mut inner)
                .filter(|n| n.kind() == "attribute")
            {
                let Some(name) = attribute.child_by_field_name("name") else {
                    continue;
                };
                let argument = attribute.named_child(1).and_then(|n| string(n, text));
                match &text[name.byte_range()] {
                    "doc" => out.doc = argument.as_deref().and_then(first_line),
                    "group" => out.group = argument.filter(|g| !g.is_empty()),
                    "private" => out.private = true,
                    "default" => out.default = true,
                    "confirm" => out.confirm = Some(argument),
                    _ => {}
                }
            }
        }
        out
    }
}

fn dependencies(recipe: Node<'_>, text: &str) -> Vec<Vec<String>> {
    let mut cursor = recipe.walk();
    recipe
        .children_by_field_name("dependency", &mut cursor)
        .filter_map(|d| d.child_by_field_name("recipe"))
        .map(|p| path(p, text))
        .collect()
}

fn params(recipe: Node<'_>, text: &str) -> Vec<Param> {
    let Some(list) = recipe.child_by_field_name("parameters") else {
        return Vec::new();
    };
    let mut cursor = list.walk();
    list.named_children(&mut cursor)
        .filter_map(|node| {
            let option = match node.kind() {
                "option" => true,
                "positional" => false,
                _ => return None,
            };
            let name = word(node.child_by_field_name("name")?, text);
            let ty = node.child_by_field_name("type");
            // With no type an option is a flag, a positional a string.
            let bool_type = match ty {
                Some(ty) => &text[ty.byte_range()] == "bool",
                None => option,
            };
            let mut ty_cursor = node.walk();
            let values = ty
                .filter(|t| t.kind() == "enum_type")
                .map(|t| {
                    t.named_children(&mut ty_cursor)
                        .filter_map(|n| string(n, text))
                        .collect()
                })
                .unwrap_or_default();
            Some(Param {
                name,
                option,
                values,
                flag: option && bool_type,
                list: ty.is_some_and(|t| t.kind() == "list_type"),
                required: node.child_by_field_name("default").is_none() && !(option && bool_type),
            })
        })
        .collect()
}
