//! A jigfile read, as a tree, as run icons and as rows; no jig needed.

mod common;

use serde_json::{json, Value};
use std::path::Path;
use weep_cargo::build::Node;
use weep_jig::read::{self, Jigfile};
use weep_jig::rows::{Ask, Fields};
use weep_jig::{project, rows};

fn shown(nodes: &[Node], depth: usize, out: &mut Vec<String>) {
    for node in nodes {
        let note = if node.note.is_empty() { "" } else { " | " };
        out.push(format!(
            "{}{}{note}{}",
            "  ".repeat(depth),
            node.label,
            node.note
        ));
        shown(&node.children, depth + 1, out);
    }
}

#[test]
fn the_tree_is_jigs_own_list() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    common::write(root);
    let loaded = project::load(root).unwrap();
    let tree = loaded.tree(&Value::Null);
    let mut out = Vec::new();
    shown(&tree[0].children, 0, &mut out);
    assert_eq!(
        out,
        [
            "common | From tools",
            "here | Where: \"here\"",
            "there",
            "wipe",
            "needs",
            "pick",
            "say",
            "  hello | Say it",
            "data",
            "  db | Database tasks",
            "    migrate | Apply them",
            "    deep",
            "      g",
            "        down",
            "lib",
            "  ask",
        ]
    );
    assert_eq!(tree[0].note, "jigfile");
    let node = weep_cargo::build::find(&tree, "recipe:hello").unwrap();
    assert_eq!(
        node.tip.as_deref(),
        Some("jig hello <name> [--shout] --to <value> [--quiet] [more]...")
    );
    let pick = weep_cargo::build::find(&tree, "recipe:pick").unwrap();
    assert_eq!(
        pick.tip.as_deref(),
        Some("jig pick <which> [how: a|b] [--on]")
    );
    let common = weep_cargo::build::find(&tree, "recipe:common").unwrap();
    assert_eq!(common.file, Some(root.join("tools/common.jig")));

    let launch = loaded
        .launch(&Value::Null, "recipe:db::deep::down", "run")
        .unwrap();
    assert!(!launch.debug);
    assert_eq!(launch.row["type"], "weep.jig");
    assert_eq!(launch.row["name"], "jig db::deep::down");
    assert_eq!(
        launch.row["file"],
        root.join("jigfile").display().to_string()
    );
    assert!(loaded.launch(&Value::Null, "recipe:gone", "run").is_none());
    // The folder of a module is no project of its own.
    assert!(loaded.covers(&root.join("sub/lib/jigfile")));
    assert!(loaded.covers(&root.join("Jigfile")));
    assert!(!loaded.covers(&root.join("sub/jigfile")));
    assert!(loaded.notes(&Value::Null).is_empty());
    assert!(!common::ran(root));
}

#[test]
fn icons_stand_on_recipes_and_name_the_root_that_runs_them() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    common::write(root);
    let of = |rel: &str, text: &str| -> Vec<(String, String, String)> {
        let word = |v: &Value| v.as_str().unwrap().to_string();
        project::places(&root.join(rel), root, text)
            .into_iter()
            .map(|p| {
                let name: String = text.chars().skip(p.name.start).take(p.name.len()).collect();
                let row = &p.launch.row;
                (name, word(&row["file"]), word(&row["recipe"]))
            })
            .collect()
    };
    let one = |name: &str, file: &str, recipe: &str| {
        vec![(name.to_string(), file.to_string(), recipe.to_string())]
    };
    // The text as typed, not the disk's; chars, not bytes.
    assert_eq!(
        of("jigfile", "# äöü\nnew:\n    echo\n"),
        one("new", "jigfile", "new")
    );
    assert_eq!(
        of("sub/deep/mod.jig", "up:\n    pwd\n"),
        one("up", "jigfile", "db::deep::up")
    );
    assert_eq!(
        of("tools/common.jig", "common:\n"),
        one("common", "jigfile", "common")
    );
    // A root by its name is its own, though another takes it as a module.
    assert_eq!(
        of("sub/lib/jigfile", "ask:\n"),
        one("ask", "sub/lib/jigfile", "ask")
    );
    // One no root reaches is a root of its own.
    std::fs::write(root.join("alone.jig"), "").unwrap();
    assert_eq!(of("alone.jig", "x:\n"), one("x", "alone.jig", "x"));
    // Every recipe of the file, the private one's too.
    let names: Vec<String> = of("jigfile", common::JIGFILE)
        .into_iter()
        .map(|(name, _, _)| name)
        .collect();
    assert_eq!(
        names,
        ["hello", "here", "there", "wipe", "hid", "needs", "pick"]
    );
    assert!(of("jigfile", "").is_empty());
    assert!(!common::ran(root));
}

#[test]
fn rows_are_offered_for_what_the_list_shows() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    common::write(root);
    std::fs::create_dir(root.join("web")).unwrap();
    std::fs::write(root.join("web/.jigfile"), "build:\n").unwrap();
    std::fs::write(root.join("web/loose.jig"), "loose:\n").unwrap();
    let files = [
        "jigfile",
        "sub/db.jig",
        "sub/lib/jigfile",
        "web/.jigfile",
        "web/loose.jig",
    ];
    let names = |existing: &[(String, Fields)]| -> Vec<String> {
        rows::offered_rows(root, &files, existing)
            .iter()
            .map(|r| r["name"].as_str().unwrap().to_string())
            .collect()
    };
    let all = names(&[]);
    assert_eq!(
        all,
        [
            "jig common",
            "jig here",
            "jig there",
            "jig wipe",
            "jig needs",
            "jig pick",
            "jig hello",
            "jig db::migrate",
            "jig db::deep::down",
            "jig lib::ask",
            "jig build (web)",
        ]
    );
    // One run.json has, by its name or by what it runs, is left out.
    let fields = Fields {
        file: Some("./web/.jigfile".into()),
        recipe: Some("build".into()),
        ..Fields::default()
    };
    let existing = [
        ("jig here".to_string(), Fields::default()),
        ("mine".to_string(), fields),
    ];
    let left = names(&existing);
    assert_eq!(left.len(), all.len() - 2);
    assert!(!left.contains(&"jig here".to_string()) && !left.contains(&"jig build (web)".into()));
    assert!(rows::offered_rows(&root.join("tools"), &["common.jig"], &[]).is_empty());
    assert_eq!(
        rows::offered_rows(root, &["jigfile"], &[])[7],
        json!({"type": "weep.jig", "name": "jig db::migrate", "file": "jigfile", "recipe": "db::migrate"})
    );
    assert!(!common::ran(root));
}

#[test]
fn a_start_asks_for_arguments_and_for_a_yes() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    common::write(root);
    let row = |recipe: &str| Fields {
        file: Some("jigfile".into()),
        recipe: Some(recipe.into()),
        ..Fields::default()
    };
    let arguments = |usage: &str, needs: &str| {
        Some(Ask::Arguments {
            usage: usage.into(),
            needs: needs.into(),
        })
    };
    assert_eq!(
        row("hello").asks(root),
        arguments(
            "jig hello <name> --to <value> [--shout] [--quiet] [more]...",
            "hello needs name and --to"
        )
    );
    // An alias is its recipe; a default gives nothing to ask.
    assert!(row("h").asks(root).is_some());
    assert_eq!(row("common").asks(root), None);
    assert_eq!(row("db::migrate").asks(root), None);
    let given = Fields {
        args: vec!["x".into()],
        ..row("hello")
    };
    assert_eq!(given.asks(root), None);
    // A question that is no plain text is not guessed at, one of a recipe
    // run first is asked too, and one answered is not.
    assert_eq!(
        row("wipe").asks(root),
        Some(Ask::Confirm { question: None })
    );
    let really = Some(Ask::Confirm {
        question: Some("Really?".into()),
    });
    assert_eq!(row("needs").asks(root), really);
    assert_eq!(row("lib::ask").asks(root), really);
    let answered = Fields {
        yes: true,
        ..row("wipe")
    };
    assert_eq!(answered.asks(root), None);
    // No such recipe, no jigfile: jig says so.
    assert_eq!(row("gone").asks(root), None);
    let nowhere = Fields {
        file: Some("none/jigfile".into()),
        ..row("hello")
    };
    assert_eq!(nowhere.asks(root), None);
    // Nothing in "recipe" is an option of jig's own.
    for bad in ["--ui", "-f", "a b", "a::", "db::--yes", ""] {
        assert!(row(bad).line(root).is_err(), "{bad}");
    }
    assert!(!common::ran(root));
}

#[test]
fn what_leads_nowhere_or_back_ends() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let put = |rel: &str, text: &str| std::fs::write(root.join(rel), text).unwrap();
    put(
        "jigfile",
        "import \"a.jig\"\nmod gone\nmod m \"{{x}}\"\nimport \"no.jig\"\nx:\n",
    );
    put("a.jig", "import \"jigfile\"\nmod b \"a.jig\"\ny:\n");
    let read = Jigfile::read(&root.join("jigfile")).unwrap();
    let names: Vec<&str> = read.root.recipes.iter().map(|r| r.name.as_str()).collect();
    assert_eq!(names, ["y", "x"]);
    assert_eq!(read.missing, ["mod gone", "import \"no.jig\""]);
    let notes = project::load(root).unwrap().notes(&Value::Null);
    assert_eq!(notes[0], "mod gone: no such file, so jig runs nothing here");
    // A file that doubles at each step stops at the limit.
    for i in 0..30 {
        let next = i + 1;
        put(
            &format!("d{i}.jig"),
            &format!("mod l \"d{next}.jig\"\nmod r \"d{next}.jig\"\n"),
        );
    }
    put("d30.jig", "z:\n");
    let read = Jigfile::read(&root.join("d0.jig")).unwrap();
    assert!(read.files.len() <= 200, "{}", read.files.len());
    // A folder with no jigfile.
    let empty = tempfile::tempdir().unwrap();
    assert!(project::load(empty.path()).is_err());
    assert_eq!(read::jigfile_in(empty.path()), None);
    assert!(rows::offered_rows(Path::new("/nowhere"), &["jigfile"], &[]).is_empty());
}
