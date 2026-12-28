//! The packs loaded again while WEEP runs (`docs/plugins.md`, "What is
//! live"): a process of its own, since the language table, the grammars
//! and `WEEP_CONFIG_DIR` are the process's.

use std::fs;
use std::path::{Path, PathBuf};
use weep_settings::Settings;

fn copy(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for entry in fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy(&entry.path(), &target);
        } else {
            fs::copy(entry.path(), target).unwrap();
        }
    }
}

fn settings(enabled: &[&str], disabled: &[&str]) -> Settings {
    let mut s = Settings::default();
    s.set("weep.packs.enabled", serde_json::json!(enabled));
    s.set("weep.packs.disabled", serde_json::json!(disabled));
    s
}

fn test_pack() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/packs/wasm-json")
}

#[test]
fn packs_switched_installed_and_widened_while_weep_runs() {
    let config = tempfile::tempdir().unwrap();
    // Before anything reads WEEP's folder in this process.
    std::env::set_var("WEEP_CONFIG_DIR", config.path());
    let packs = weep_pack::user_packs_dir().unwrap();
    copy(&test_pack(), &packs.join("wasm-json"));
    let file = weep_pack::Granted::file().unwrap();
    let wjson = Path::new("a.wjson");

    // At start: off, so no row and no grammar.
    let loaded = weep_pack::start(&settings(&[], &[]), &[]).unwrap();
    assert!(loaded.refused.is_empty(), "{:?}", loaded.refused);
    let g0 = weep_lang::generation();
    assert_eq!(weep_lang::of_path(wjson), None);
    assert!(weep_syntax::grammars::find("jsonw").is_none());

    // Enabled: its row and its grammar, a new table; its grant recorded.
    let loaded = weep_pack::reload(&settings(&["wasm-json"], &[]), &[]);
    assert!(loaded.refused.is_empty(), "{:?}", loaded.refused);
    assert_eq!(weep_lang::generation(), g0 + 1);
    assert_eq!(weep_lang::of_path(wjson).unwrap().id, "wasm-json");
    let grammar = weep_syntax::Language::from_path(wjson).expect("its grammar");
    assert!(grammar.is_pack());
    assert!(grammar.reports_syntax_errors());
    assert_eq!(loaded.to_grant.len(), 1);
    assert!(weep_pack::Granted::read(&file).of("wasm-json").is_some());

    // Loaded again unchanged: the grammar is not compiled again.
    let loaded = weep_pack::reload(&settings(&["wasm-json"], &[]), &[]);
    assert!(loaded.refused.is_empty() && loaded.to_grant.is_empty());
    assert_eq!(weep_syntax::Language::from_path(wjson), Some(grammar));

    // A bundled pack disabled: its rows go, the user's pack stays.
    weep_pack::reload(&settings(&["wasm-json"], &["markdown"]), &[]);
    assert_eq!(weep_lang::of_path(Path::new("a.md")), None);
    assert!(weep_lang::of_path(wjson).is_some());
    assert_eq!(
        weep_syntax::Language::Markdown.row().id,
        "markdown",
        "a grammar held still finds its row, in an earlier table"
    );

    // Disabled: its row goes; the grammar is given to no file.
    weep_pack::reload(&settings(&[], &[]), &[]);
    assert_eq!(weep_lang::of_path(wjson), None);
    assert_eq!(weep_syntax::Language::from_path(wjson), None);
    assert!(weep_lang::of_path(Path::new("a.md")).is_some());
    // What held the grammar still has its row.
    assert_eq!(grammar.row().id, "wasm-json");

    // Its grammar's file changed (an update): compiled again, and the new
    // one is the grammar from now on.
    let wasm = packs.join("wasm-json/grammars/jsonw/jsonw.wasm");
    let mut bytes = fs::read(&wasm).unwrap();
    // A custom section at the end: the same module, other bytes.
    bytes.extend([0, 4, 1, b'x', 0, 0]);
    fs::write(&wasm, bytes).unwrap();
    let loaded = weep_pack::reload(&settings(&["wasm-json"], &[]), &[]);
    assert!(loaded.refused.is_empty(), "{:?}", loaded.refused);
    let newer = weep_syntax::Language::from_path(wjson).unwrap();
    assert_ne!(newer, grammar);
    assert_eq!(newer.grammar(), "jsonw");

    // Its row says that what the grammar cannot read is no problem.
    let rows = packs.join("wasm-json/languages.toml");
    let text = fs::read_to_string(&rows).unwrap();
    fs::write(&rows, format!("{text}syntax_errors = false\n")).unwrap();
    let loaded = weep_pack::reload(&settings(&["wasm-json"], &[]), &[]);
    assert!(loaded.refused.is_empty(), "{:?}", loaded.refused);
    assert!(!weep_syntax::Language::from_path(wjson)
        .unwrap()
        .reports_syntax_errors());

    // A new version that asks for more: refused, said as widened, its
    // new asks recorded as seen (the app turns it off).
    let manifest = packs.join("wasm-json/pack.toml");
    let text = fs::read_to_string(&manifest).unwrap();
    fs::write(
        &manifest,
        format!("{text}\n[capabilities]\nreadWorkspace = true\n"),
    )
    .unwrap();
    let loaded = weep_pack::reload(&settings(&["wasm-json"], &[]), &[]);
    assert_eq!(loaded.widened.len(), 1);
    assert_eq!(loaded.refused.len(), 1);
    assert!(
        loaded.refused[0].reasons[0].contains("Read the files of the workspace"),
        "{:?}",
        loaded.refused
    );
    assert_eq!(weep_lang::of_path(wjson), None);
    assert!(
        weep_pack::Granted::read(&file)
            .of("wasm-json")
            .unwrap()
            .read_workspace
    );
    // Enabled again (the user's act): it loads.
    let loaded = weep_pack::reload(&settings(&["wasm-json"], &[]), &[]);
    assert!(loaded.refused.is_empty(), "{:?}", loaded.refused);
    assert!(weep_lang::of_path(wjson).is_some());
}
