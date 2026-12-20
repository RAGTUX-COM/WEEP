use super::*;
use std::fs;

fn write(dir: &Path, id: &str, manifest: &str, languages: &str) -> PathBuf {
    let folder = dir.join(id);
    fs::create_dir_all(&folder).unwrap();
    fs::write(folder.join(layout::MANIFEST), manifest).unwrap();
    if !languages.is_empty() {
        fs::write(folder.join(layout::LANGUAGES), languages).unwrap();
    }
    folder
}

/// The worlds a host with the `plugins` feature speaks.
const HOST: &[&str] = &["weep:pack@0.1.0"];

fn manifest(id: &str) -> String {
    format!("id = \"{id}\"\nname = \"{id}\"\nversion = \"1.0.0\"\n")
}

const ZIG: &str = r#"
[[language]]
id = "zig"
name = "Zig"
extensions = ["zig", "zon"]
grammar = "c"
line_comment = "// "
servers = ["zls"]

[[server]]
id = "zls"
name = "ZLS"
programs = [{ name = "zls" }]
settings = "zig.zls"
"#;

fn on(enabled: &[&str], disabled: &[&str]) -> Selection {
    Selection {
        enabled: enabled.iter().map(|s| s.to_string()).collect(),
        disabled: disabled.iter().map(|s| s.to_string()).collect(),
    }
}

fn ids(rows: &Rows) -> Vec<&'static str> {
    rows.languages.iter().map(|l| l.id).collect()
}

/// No behaviour change for a user without packs: the table [`load`] puts
/// together is the table every lookup had before packs.
#[test]
fn without_packs_the_table_is_the_bundled_one() {
    let dir = tempfile::tempdir().unwrap();
    let loaded = load(&Selection::default(), Some(dir.path()), &[]);
    assert!(loaded.refused.is_empty(), "{:?}", loaded.refused);
    assert!(loaded.user.is_empty());
    assert_eq!(loaded.rows, Rows::bundled(|_| false));
    assert_eq!(loaded.rows.languages, weep_lang::LANGUAGES[..]);
    assert_eq!(loaded.rows.servers, weep_lang::SERVERS[..]);
    assert_eq!(
        loaded.rows.formatters,
        weep_lang::formatters::FORMATTERS[..]
    );
}

/// Every bundled pack is in the format a third party writes: its manifest
/// passes, its id is its folder's, and its rows pass the claims against the
/// table without it (its keys are kept as they were, Fleet's and `weep.`).
#[test]
fn the_bundled_packs_pass_their_own_checks() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packs");
    for pack in weep_lang::bundled_packs() {
        let m = Manifest::parse(pack.manifest).unwrap();
        assert_eq!(m.id, pack.id);
        assert!(
            m.problems(&[]).is_empty(),
            "{}: {:?}",
            pack.id,
            m.problems(&[])
        );
        assert!(m.capabilities.none() && m.world.is_none());
        let folder = root.join(pack.id);
        assert_eq!(
            fs::read_to_string(folder.join(layout::LANGUAGES)).unwrap(),
            pack.languages
        );
        let read = read_folder(&folder, &[]).unwrap();
        let (owned, refused) = bundled_owned(|b| b != pack.id);
        assert!(refused.is_empty());
        let problems = claims::problems(pack.id, &read.rows, &owned, true);
        assert!(problems.is_empty(), "{}: {problems:?}", pack.id);
        // `weep --check-pack packs/jig` says it would load (beside a note
        // that the bundled one must be disabled first).
        let checked = check_folder(&folder, &[]);
        if pack.id == "jig" {
            assert!(checked.problems.is_empty(), "{:?}", checked.problems);
        }
        assert!(checked
            .notes
            .iter()
            .any(|n| n.contains("weep.packs.disabled")));
    }
}

#[test]
fn a_disabled_bundled_pack_leaves_the_table() {
    let loaded = load(&on(&[], &["c-cpp"]), None, &[]);
    assert!(!ids(&loaded.rows).contains(&"c"));
    assert!(!loaded.rows.servers.iter().any(|s| s.id == "clangd"));
    assert!(ids(&loaded.rows).contains(&"jig"));
}

#[test]
fn a_user_pack_loads_only_when_enabled() {
    let dir = tempfile::tempdir().unwrap();
    write(dir.path(), "zig", &manifest("zig"), ZIG);
    let off = load(&Selection::default(), Some(dir.path()), &[]);
    assert!(!ids(&off.rows).contains(&"zig"));
    let loaded = load(&on(&["zig"], &[]), Some(dir.path()), &[]);
    assert!(loaded.refused.is_empty(), "{:?}", loaded.refused);
    assert_eq!(ids(&loaded.rows).last(), Some(&"zig"));
    assert_eq!(loaded.rows.servers.last().unwrap().id, "zls");
    assert_eq!(loaded.user[0].manifest.id, "zig");
}

#[test]
fn a_pack_that_claims_what_is_taken_is_refused_with_the_reason() {
    let dir = tempfile::tempdir().unwrap();
    write(
        dir.path(),
        "rusty",
        &manifest("rusty"),
        "[[language]]\nid = \"rust\"\nname = \"Rust 2\"\nextensions = [\"rs\"]\nrun_types = [\"cargo\"]\ntest_runners = [{ run_type = \"cargo\", runner = \"libtest\" }]\nbuild_tool = \"cargo\"\n",
    );
    let loaded = load(&on(&["rusty"], &[]), Some(dir.path()), &[]);
    assert_eq!(loaded.rows, Rows::bundled(|_| false));
    let reasons = &loaded.refused[0].reasons;
    for what in [
        "the language `rust` is taken by WEEP's own rows",
        "the extension `rs`",
        "the run.json type `cargo`",
        "the test runner `libtest`",
        "the build tool `cargo`",
    ] {
        assert!(
            reasons.iter().any(|r| r.starts_with(what)),
            "{what}: {reasons:?}"
        );
    }
    // A pack's rows are taken by the bundled pack that has them.
    write(
        dir.path(),
        "hdr",
        &manifest("hdr"),
        "[[language]]\nid = \"hdr\"\nname = \"Header\"\nextensions = [\"h\"]\n",
    );
    let loaded = load(&on(&["hdr"], &[]), Some(dir.path()), &[]);
    assert_eq!(
        loaded.refused[0].reasons,
        ["the extension `h` is taken by the bundled pack c-cpp"]
    );
    // With C and C++ disabled, `.h` is free.
    let loaded = load(&on(&["hdr"], &["c-cpp"]), Some(dir.path()), &[]);
    assert!(loaded.refused.is_empty());
    // Two user packs: the first enabled has it.
    write(dir.path(), "zig", &manifest("zig"), ZIG);
    let zig2 = ZIG
        .replace("\"zig\", \"zon\"", "\"zig2\"")
        .replace("id = \"zig\"", "id = \"zig2\"");
    write(
        dir.path(),
        "zag",
        &manifest("zag"),
        &zig2.replace("zig.zls", "zag.zls"),
    );
    let loaded = load(&on(&["zig", "zag"], &[]), Some(dir.path()), &[]);
    assert_eq!(
        loaded.refused[0].reasons,
        ["the server `zls` is taken by the pack zig"]
    );
}

#[test]
fn a_pack_keeps_its_settings_under_its_id() {
    let dir = tempfile::tempdir().unwrap();
    let outside = ZIG.replace("zig.zls", "lsp.zls") + "program_key = \"weep.zls.path\"\n";
    write(dir.path(), "zig", &manifest("zig"), &outside);
    let loaded = load(&on(&["zig"], &[]), Some(dir.path()), &[]);
    assert_eq!(
        loaded.refused[0].reasons,
        [
            "`zls`'s settings key `lsp.zls` is not under `zig.`",
            "`zls`'s settings key `weep.zls.path` is not under `zig.`",
        ]
    );
    // Nor may its id be the first part of WEEP's keys.
    for id in ["weep", "lsp", "prettier"] {
        write(dir.path(), id, &manifest(id), "");
        let loaded = load(&on(&[id], &[]), Some(dir.path()), &[]);
        assert!(
            loaded.refused[0].reasons[0].contains("settings keys"),
            "{id}"
        );
    }
}

#[test]
fn what_a_folder_may_not_be() {
    let dir = tempfile::tempdir().unwrap();
    // The id is not the folder's name.
    write(dir.path(), "a", &manifest("b"), "");
    // A component without a world.
    let code = write(dir.path(), "c", &manifest("c"), "");
    fs::write(code.join(layout::COMPONENT), b"\0asm").unwrap();
    // A grammar WEEP does not have, a server no language names.
    write(
        dir.path(),
        "d",
        &manifest("d"),
        "[[language]]\nid = \"d\"\nname = \"D\"\ngrammar = \"d\"\n[[server]]\nid = \"serve-d\"\nname = \"serve-d\"\nprograms = [{ name = \"serve-d\" }]\n",
    );
    let loaded = load(
        &on(&["a", "c", "d", "missing", "no way"], &[]),
        Some(dir.path()),
        HOST,
    );
    let reasons = |id: &str| {
        loaded
            .refused
            .iter()
            .find(|r| r.id == id)
            .unwrap()
            .reasons
            .join("; ")
    };
    assert!(reasons("a").contains("is not the folder's name"));
    assert!(reasons("c").contains("names no world"));
    assert!(reasons("d").contains("grammar `d`"));
    assert!(reasons("d").contains("no language of the pack names the server `serve-d`"));
    assert!(reasons("missing").contains("no folder"));
    assert!(reasons("no way").contains("not ASCII"));
    assert_eq!(loaded.rows, Rows::bundled(|_| false));
}

/// A user's jig pack stands in for the bundled one only once that one is
/// disabled.
#[test]
fn a_user_pack_may_replace_a_disabled_bundled_one() {
    let dir = tempfile::tempdir().unwrap();
    let jig = weep_lang::bundled_packs()
        .iter()
        .find(|p| p.id == "jig")
        .unwrap();
    let newer = jig
        .languages
        .replace("[\"jig\"]\nfile_names", "[\"jig\", \"jg\"]\nfile_names");
    write(dir.path(), "jig", &manifest("jig"), &newer);
    let loaded = load(&on(&["jig"], &[]), Some(dir.path()), &[]);
    assert!(loaded.refused[0].reasons[0].contains("weep.packs.disabled"));
    let loaded = load(&on(&["jig"], &["jig"]), Some(dir.path()), &[]);
    assert!(loaded.refused.is_empty(), "{:?}", loaded.refused);
    let row = loaded
        .rows
        .languages
        .iter()
        .find(|l| l.id == "jig")
        .unwrap();
    assert_eq!(row.extensions, ["jig", "jg"]);
}

/// Only the user's own settings enable a pack; a workspace's
/// `weep.packs.recommended` is reported and enables nothing.
#[test]
fn a_workspace_recommends_and_enables_nothing() {
    let user = weep_settings::Settings::parse(
        r#"{"weep.packs.enabled": ["zig", 3], "weep.packs.disabled": ["jig"]}"#,
    )
    .unwrap();
    let selection = Selection::from_user(&user);
    assert_eq!(selection, on(&["zig"], &["jig"]));
    let layer: serde_json::Map<String, serde_json::Value> = serde_json::from_str(
        r#"{"weep.packs.recommended": ["zig", "odin", "jig", "c-cpp", "odin", "bad id"],
            "weep.packs.enabled": ["odin"]}"#,
    )
    .unwrap();
    assert_eq!(recommended(&layer, &selection), ["odin", "jig"]);
    // The workspace's own `weep.packs.enabled` is not read: the selection
    // comes from the user's settings, and `load` reads only the folder it
    // is handed (WEEP's config folder at start, never a workspace's).
    let workspace = tempfile::tempdir().unwrap();
    write(
        &workspace.path().join(".weep/packs"),
        "odin",
        &manifest("odin"),
        "",
    );
    let loaded = load(&selection, None, &[]);
    assert!(loaded.user.is_empty());
}

#[test]
fn check_folder_says_what_is_wrong_and_what_is_not_read() {
    let dir = tempfile::tempdir().unwrap();
    let folder = write(dir.path(), "zig", &manifest("zig"), ZIG);
    fs::create_dir(folder.join(layout::GRAMMARS)).unwrap();
    fs::write(folder.join("README.md"), "zig").unwrap();
    let ok = check_folder(&folder, &[]);
    assert!(ok.problems.is_empty(), "{:?}", ok.problems);
    assert_eq!(
        ok.notes,
        [
            "README.md: not part of a pack's folder; left alone",
            "grammars: not read yet: a pack's own grammars come with step 2",
        ]
    );
    let bad = write(
        dir.path(),
        "c",
        "id = \"c\"\nname = \"C again\"\nversion = \"1\"\n[capabilities]\nnetwork = true\n",
        "[[language]]\nid = \"c\"\nname = \"C\"\n",
    );
    let checked = check_folder(&bad, &[]);
    assert!(checked.pack.is_none());
    assert_eq!(checked.problems.len(), 1, "{:?}", checked.problems);
    assert!(
        checked.problems[0].contains("network"),
        "{:?}",
        checked.problems
    );
    let checked = check_folder(&dir.path().join("nothing"), &[]);
    assert!(checked.problems[0].starts_with("no pack.toml"));
}

/// A pack with code loads when the host speaks its world, and is refused
/// with the reason when this build has no host.
#[test]
fn a_pack_with_code_loads_where_its_world_is_spoken() {
    let dir = tempfile::tempdir().unwrap();
    let text = manifest("words")
        + "world = \"weep:pack@0.1.0\"\nparts = [\"actions\"]\n[capabilities]\nreadDocument = true\n";
    let folder = write(dir.path(), "words", &text, "");
    fs::write(folder.join(layout::COMPONENT), b"\0asm").unwrap();
    let loaded = load(&on(&["words"], &[]), Some(dir.path()), HOST);
    assert!(loaded.refused.is_empty(), "{:?}", loaded.refused);
    let pack = &loaded.user[0];
    assert_eq!(pack.component(), Some(folder.join("pack.wasm")));
    assert_eq!(pack.data_dir(), Some(folder.join("data")));
    assert_eq!(pack.manifest.parts, [CodePart::Actions]);
    let without = load(&on(&["words"], &[]), Some(dir.path()), &[]);
    assert!(without.user.is_empty());
    assert!(
        without.refused[0].reasons[0].contains("without the `plugins` feature"),
        "{:?}",
        without.refused
    );
    // A world with no component.
    fs::remove_file(folder.join(layout::COMPONENT)).unwrap();
    let loaded = load(&on(&["words"], &[]), Some(dir.path()), HOST);
    assert!(loaded.refused[0].reasons[0].contains("no pack.wasm"));
    // The repository's sample pack reads as one with code.
    let sample = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/pack");
    let m = Manifest::parse(&fs::read_to_string(sample.join("pack.toml")).unwrap()).unwrap();
    assert!(m.problems(HOST).is_empty(), "{:?}", m.problems(HOST));
}
