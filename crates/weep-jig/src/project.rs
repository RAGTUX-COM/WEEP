//! A root jigfile as a project of the build tool's tool
//! (`weep_cargo::build::Project`), and a jigfile's run icons.
//!
//! The tree is `jig --list`'s: the recipes with no group, each group with
//! its recipes and modules, the modules with no group; private ones left
//! out. A recipe runs as WEEP's `weep.jig` row; nothing is debugged.

use crate::read::{self, Jigfile, Module, Recipe};
use crate::rows;
use std::borrow::Cow;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use weep_cargo::build::{
    Action, ActionKind, Choices, Icon, Launch, Loaded, Node, Place, Project, Words,
};

/// What the tool says for jig's kind of project. WEEP's own words
/// (estimates).
pub const WORDS: Words = Words {
    name: Cow::Borrowed("jig"),
    icon: Cow::Borrowed("weep/file-jig"),
    glyph: Cow::Borrowed("j"),
    units: Cow::Borrowed("Recipes"),
    options: Cow::Borrowed("More"),
    empty: Cow::Borrowed("Open a folder with a jigfile to see its recipes"),
    failed: Cow::Borrowed("The jigfile was not read"),
    loading: Cow::Borrowed("Reading the jigfile…"),
    refused: Cow::Borrowed("Not changed"),
};

#[derive(Debug)]
pub struct JigProject {
    dir: PathBuf,
    jigfile: Jigfile,
}

/// Reads the project of the root jigfile in `dir`.
pub fn load(dir: &Path) -> Loaded {
    let path = read::jigfile_in(dir).ok_or_else(|| format!("{}: no jigfile", dir.display()))?;
    Ok(Arc::new(JigProject {
        dir: dir.to_path_buf(),
        jigfile: Jigfile::read(&path)?,
    }))
}

/// The groups of a module's listed recipes and modules, in the order they
/// come.
fn groups(module: &Module) -> Vec<&str> {
    let recipes = module.recipes.iter().filter(|r| !r.private);
    let modules = module.modules.iter().filter(|m| !m.private);
    let mut out: Vec<&str> = Vec::new();
    for group in recipes
        .filter_map(|r| r.group.as_deref())
        .chain(modules.filter_map(|m| m.group.as_deref()))
    {
        if !out.contains(&group) {
            out.push(group);
        }
    }
    out
}

/// A module's listed recipes and modules under one heading (`None`: no
/// group's).
fn under<'a>(module: &'a Module, group: Option<&'a str>) -> (Vec<&'a Recipe>, Vec<&'a Module>) {
    (
        module
            .recipes
            .iter()
            .filter(|r| !r.private && r.group.as_deref() == group)
            .collect(),
        module
            .modules
            .iter()
            .filter(|m| !m.private && m.group.as_deref() == group)
            .collect(),
    )
}

/// Each recipe `jig --list` lists, in the tree's order, with its module.
pub fn listed<'a>(module: &'a Module, each: &mut dyn FnMut(&'a Module, &'a Recipe)) {
    let (recipes, modules) = under(module, None);
    recipes.into_iter().for_each(|r| each(module, r));
    for group in groups(module) {
        let (recipes, modules) = under(module, Some(group));
        recipes.into_iter().for_each(|r| each(module, r));
        modules.into_iter().for_each(|m| listed(m, each));
    }
    modules.into_iter().for_each(|m| listed(m, each));
}

fn recipe_node(module: &Module, recipe: &Recipe) -> Node {
    let mut path = module.path.clone();
    path.push(recipe.name.clone());
    let usage: Vec<String> = recipe.params.iter().map(|p| p.usage()).collect();
    let mut tip = format!("jig {}", path.join("::"));
    for word in usage {
        tip.push(' ');
        tip.push_str(&word);
    }
    Node {
        id: format!("recipe:{}", path.join("::")),
        label: recipe.name.clone(),
        note: recipe.summary.clone().unwrap_or_default(),
        icon: Some(Icon::Script),
        tip: Some(tip),
        file: Some(recipe.file.clone()),
        actions: vec![Action {
            id: "run".into(),
            kind: ActionKind::Run,
            label: format!("Run '{}'", recipe.name),
        }],
        ..Node::default()
    }
}

fn module_node(module: &Module) -> Node {
    Node {
        id: format!("module:{}", module.path.join("::")),
        label: module.name.clone(),
        note: module.summary.clone().unwrap_or_default(),
        icon: Some(Icon::Unit),
        tip: Some(module.file.display().to_string()),
        file: Some(module.file.clone()),
        children: children(module),
        ..Node::default()
    }
}

fn children(module: &Module) -> Vec<Node> {
    let nodes = |(recipes, modules): (Vec<&Recipe>, Vec<&Module>)| -> Vec<Node> {
        recipes
            .into_iter()
            .map(|r| recipe_node(module, r))
            .chain(modules.into_iter().map(module_node))
            .collect()
    };
    let (recipes, modules) = under(module, None);
    let mut out = nodes((recipes, Vec::new()));
    out.extend(groups(module).into_iter().map(|group| Node {
        id: format!("group:{}\t{group}", module.path.join("::")),
        label: group.to_string(),
        icon: Some(Icon::Group),
        children: nodes(under(module, Some(group))),
        ..Node::default()
    }));
    out.extend(nodes((Vec::new(), modules)));
    out
}

impl Project for JigProject {
    fn root(&self) -> &Path {
        &self.dir
    }

    fn covers(&self, manifest: &Path) -> bool {
        // Its own, one beside it that jig passes over, and its modules'.
        manifest.parent() == Some(self.dir.as_path()) && read::is_root(manifest) || {
            let real = manifest.canonicalize();
            let real = real.as_deref().unwrap_or(manifest);
            self.jigfile.files.iter().any(|(file, _)| file == real)
        }
    }

    fn tree(&self, _: &Choices) -> Vec<Node> {
        let name = |path: &Path| {
            path.file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default()
        };
        vec![Node {
            id: "jigfile".into(),
            label: name(&self.dir),
            note: name(&self.jigfile.path),
            icon: Some(Icon::Unit),
            tip: Some(self.jigfile.path.display().to_string()),
            file: Some(self.jigfile.path.clone()),
            children: children(&self.jigfile.root),
            ..Node::default()
        }]
    }

    fn launch(&self, _: &Choices, node: &str, action: &str) -> Option<Launch> {
        if action != "run" {
            return None;
        }
        let names: Vec<String> = node
            .strip_prefix("recipe:")?
            .split("::")
            .map(str::to_string)
            .collect();
        self.jigfile.root.recipe(&names)?;
        let mut row = rows::row(&self.jigfile.path, &self.dir, &names);
        // The whole path: the project does not know the workspace's root.
        row["file"] = self.jigfile.path.display().to_string().into();
        Some(Launch { row, debug: false })
    }

    fn notes(&self, _: &Choices) -> Vec<String> {
        self.jigfile
            .missing
            .iter()
            .map(|what| format!("{what}: no such file, so jig runs nothing here"))
            .collect()
    }
}

/// The run icons of a jigfile's or a module file's text: one on each
/// recipe's line, a private one's too (it runs when named). A module
/// file's recipes run from the root jigfile that reaches it, whose files
/// are read for that; a root's own text is all that is read of one.
pub fn places(path: &Path, root: &Path, text: &str) -> Vec<Place> {
    let recipes = read::recipes(text);
    if recipes.is_empty() {
        return Vec::new();
    }
    let (file, module) = read::root_of(path);
    recipes
        .into_iter()
        .map(|recipe| {
            let mut names = module.clone();
            names.push(recipe.name);
            Place {
                name: recipe.name_range,
                launch: Launch {
                    row: rows::row(&file, root, &names),
                    debug: false,
                },
            }
        })
        .collect()
}
