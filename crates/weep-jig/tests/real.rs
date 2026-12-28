//! WEEP's reading against the real `jig` (`--dump`, which evaluates
//! constants alone), and rows run by it. Skipped without `jig` on `PATH`.

mod common;

use serde_json::Value;
use std::path::Path;
use std::process::{Command, Output, Stdio};
use weep_jig::read::{Jigfile, Module};
#[cfg(unix)]
use weep_jig::rows::Fields;

fn jig(args: &[&str], dir: &Path) -> Option<Output> {
    let made = Command::new("jig")
        .args(args)
        .current_dir(dir)
        .stdin(Stdio::null())
        .output();
    if made.is_err() {
        eprintln!("skipped: no jig on PATH");
    }
    made.ok()
}

/// What both say of a module: a line per recipe and module.
fn ours(module: &Module, out: &mut Vec<String>) {
    for r in &module.recipes {
        let required: Vec<&str> = r
            .params
            .iter()
            .filter(|p| p.required)
            .map(|p| p.name.trim_start_matches('-'))
            .collect();
        let mut aliases = r.aliases.clone();
        aliases.sort();
        out.push(format!(
            "{:?} {} {:?} {:?} {} {} {required:?} {aliases:?} {}",
            module.path,
            r.name,
            r.summary,
            r.group,
            r.private,
            r.confirm.is_some(),
            r.file.display()
        ));
    }
    for m in &module.modules {
        out.push(format!(
            "{:?} {:?} {:?} {} {}",
            m.path,
            m.summary,
            m.group,
            m.private,
            m.file.display()
        ));
        ours(m, out);
    }
}

fn theirs(module: &Value, out: &mut Vec<String>) {
    let text = |v: &Value| v.as_str().map(str::to_string);
    let summary = |v: &Value| {
        text(v).and_then(|t| Some(t.lines().next()?.trim().to_string()).filter(|l| !l.is_empty()))
    };
    let list =
        |v: &Value| -> Vec<String> { v.as_array().unwrap().iter().filter_map(text).collect() };
    for r in module["recipes"].as_array().unwrap() {
        let required: Vec<&str> = r["params"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|p| p["required"] == true)
            .map(|p| p["name"].as_str().unwrap())
            .collect();
        let mut aliases = list(&r["aliases"]);
        aliases.extend(list(&r["hidden_aliases"]));
        aliases.sort();
        out.push(format!(
            "{:?} {} {:?} {:?} {} {} {required:?} {aliases:?} {}",
            list(&module["path"]),
            r["name"].as_str().unwrap(),
            summary(&r["doc"]),
            text(&r["group"]),
            r["private"],
            r["confirm"],
            r["source"]["file"].as_str().unwrap()
        ));
    }
    for m in module["modules"].as_array().unwrap() {
        out.push(format!(
            "{:?} {:?} {:?} {} {}",
            list(&m["path"]),
            summary(&m["doc"]),
            text(&m["group"]),
            m["private"],
            m["source"].as_str().unwrap()
        ));
        theirs(m, out);
    }
}

fn read_alike(jigfile: &Path) -> bool {
    let dir = jigfile.parent().unwrap();
    let file = jigfile.to_str().unwrap();
    let Some(dump) = jig(&["--file", file, "--dump"], dir) else {
        return false;
    };
    assert!(
        dump.status.success(),
        "{}",
        String::from_utf8_lossy(&dump.stderr)
    );
    let schema: Value = serde_json::from_slice(&dump.stdout).unwrap();
    let (mut a, mut b) = (Vec::new(), Vec::new());
    ours(&Jigfile::read(jigfile).unwrap().root, &mut a);
    theirs(&schema["root"], &mut b);
    assert_eq!(a, b);
    assert!(!a.is_empty());
    true
}

#[test]
fn a_jigfile_reads_as_jig_reads_it_and_runs_nothing() {
    let dir = tempfile::tempdir().unwrap();
    common::write(dir.path());
    if read_alike(&dir.path().join("jigfile")) {
        assert!(!common::ran(dir.path()));
    }
}

/// WEEP's own jigfile, never run.
#[test]
fn weeps_own_jigfile_reads_as_jig_reads_it() {
    let own = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../jigfile");
    if let Ok(own) = own.canonicalize() {
        read_alike(&own);
    }
}

/// Rows run by jig: the right root, the right folder.
#[test]
#[cfg(unix)]
fn rows_run_in_the_folders_jig_gives_them() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    common::write(&root);
    let run = |recipe: &str, working_dir: Option<&str>, yes: bool| -> Option<(bool, String)> {
        let fields = Fields {
            file: Some("jigfile".into()),
            recipe: Some(recipe.into()),
            working_dir: working_dir.map(str::to_string),
            yes,
            ..Fields::default()
        };
        let line = fields.line(&root).unwrap();
        let args: Vec<&str> = line.args.iter().map(String::as_str).collect();
        let out = jig(&args, &line.dir.unwrap())?;
        let text = String::from_utf8_lossy(&out.stdout).trim().to_string();
        Some((out.status.success(), text))
    };
    let at = |rel: &str| Some((true, root.join(rel).display().to_string()));
    if run("common", None, false).is_none() {
        return;
    }
    assert_eq!(run("common", None, false), at("tools"));
    assert_eq!(run("db::migrate", None, false), at("sub"));
    assert_eq!(run("db::deep::down", Some("sub"), false), at("sub/deep"));
    // The two that run in turn: the jigfile's folder, then `[no-cd]`'s.
    let own = root.display().to_string();
    assert_eq!(
        run("there", None, false),
        Some((true, format!("{own}\n{own}")))
    );
    assert_eq!(
        run("there", Some("sub"), false),
        Some((true, format!("{own}\n{own}/sub")))
    );
    // Its question: refused with no terminal, answered by the row.
    assert_eq!(run("needs", None, false).map(|r| r.0), Some(false));
    assert_eq!(
        run("needs", None, true),
        Some((true, format!("{own}\n{own}/sub/lib")))
    );
}
