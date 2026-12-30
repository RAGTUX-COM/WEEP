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
const HOST: &[&str] = &["weep:pack@0.1.0", "weep:pack@0.2.0"];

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
        // Without the web pack the frameworks' is refused (it names its
        // servers), and without YAML's Docker's (its Compose files); every
        // other pack stands alone.
        let refused: Vec<&str> = refused.iter().map(|r| r.id.as_str()).collect();
        if pack.id == "web" {
            assert_eq!(refused, ["web-frameworks"]);
        } else if pack.id == "yaml" {
            assert_eq!(refused, ["docker"]);
        } else {
            assert!(refused.is_empty(), "{}: {refused:?}", pack.id);
        }
        let problems = claims::problems(pack.id, &read.rows, &owned, true, &[]);
        assert!(problems.is_empty(), "{}: {problems:?}", pack.id);
        // `weep --check-pack packs/toml` says it would load (beside a note
        // that the bundled one must be disabled first).
        let checked = check_folder(&folder, &[]);
        if pack.id == "toml" {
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

/// Each bundled pack disabled alone: its rows leave, every other pack
/// loads, but the frameworks' without the web pack and Docker's without
/// YAML's, which are refused with the reason (their rows name the other
/// pack's servers) and leave no row.
#[test]
fn disabling_each_bundled_pack_leaves_the_others_or_refuses_with_the_reason() {
    let all = Rows::bundled(|_| false);
    for pack in weep_lang::bundled_packs() {
        let loaded = load(&on(&[], &[pack.id]), None, &[]);
        let gone: Vec<&str> = if pack.id == "web" {
            vec!["web", "web-frameworks"]
        } else if pack.id == "yaml" {
            vec!["yaml", "docker"]
        } else {
            vec![pack.id]
        };
        let refused: Vec<&str> = loaded.refused.iter().map(|r| r.id.as_str()).collect();
        assert_eq!(refused, gone[1..], "{}", pack.id);
        let expected = Rows::bundled(|id| gone.contains(&id));
        assert_eq!(loaded.rows, expected, "{}", pack.id);
        assert!(loaded.rows.languages.len() < all.languages.len());
        // What is left names only rows that are there.
        for l in &loaded.rows.languages {
            for s in l.servers {
                assert!(
                    loaded.rows.servers.iter().any(|x| x.id == *s),
                    "{}: {} names {s}",
                    pack.id,
                    l.id
                );
            }
        }
    }
    let loaded = load(&on(&[], &["web"]), None, &[]);
    let reasons = &loaded.refused[0].reasons;
    assert!(
        reasons
            .iter()
            .any(|r| r == "the language `vue` names no server `typescript`"),
        "{reasons:?}"
    );
    assert!(
        reasons
            .iter()
            .any(|r| r == "it needs the bundled pack web, which is disabled (weep.packs.disabled)"),
        "{reasons:?}"
    );
    // JSON without the web pack: its server, its install folder ESLint's.
    assert!(ids(&loaded.rows).contains(&"jsonc"));
    let json = loaded.rows.servers.iter().find(|s| s.id == "json").unwrap();
    assert_eq!(json.install_folder(), "eslint");
    // The web pack without the frameworks' or JSON keeps its rows and its
    // tools: ESLint's fix runs on its own server.
    let loaded = load(&on(&[], &["web-frameworks", "json"]), None, &[]);
    assert!(loaded.refused.is_empty(), "{:?}", loaded.refused);
    // The web pack's three, the C# and F# pack's CSharpier and the Go
    // pack's imports.
    assert_eq!(loaded.rows.formatters.len(), 5);
    assert!(!ids(&loaded.rows).contains(&"vue") && !ids(&loaded.rows).contains(&"json"));
}

/// `weep.packs.disabled` takes out the rows of each pack it lists and of
/// no other; Rust's, TOML's, Markdown's and SQL's as C's.
#[test]
fn each_bundled_pack_can_be_disabled() {
    let all = ids(&load(&Selection::default(), None, &[]).rows)
        .into_iter()
        .map(str::to_string)
        .collect::<Vec<_>>();
    for (pack, gone) in [
        ("rust", &["rust"][..]),
        ("toml", &["toml"]),
        ("markdown", &["markdown"]),
        ("sql", &["sql", "csv", "tsv"]),
    ] {
        let loaded = load(&on(&[], &[pack]), None, &[]);
        assert!(loaded.refused.is_empty(), "{pack}");
        let left = ids(&loaded.rows);
        let expected: Vec<&str> = all
            .iter()
            .map(String::as_str)
            .filter(|id| !gone.contains(id))
            .collect();
        assert_eq!(left, expected, "{pack}");
    }
    let loaded = load(&on(&[], &["rust"]), None, &[]);
    assert!(!loaded.rows.servers.iter().any(|s| s.id == "rust-analyzer"));
    // Every bundled pack off at once leaves no row: none is Rust's now.
    let every: Vec<&str> = weep_lang::bundled_packs().iter().map(|p| p.id).collect();
    let loaded = load(&on(&[], &every), None, &[]);
    assert!(loaded.refused.is_empty(), "{:?}", loaded.refused);
    assert_eq!(loaded.rows, Rows::default());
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

/// The YAML pack's grammar and server in another pack's row, as a row for
/// the Compose files writes it (`docs/yaml.md`, "Another pack's YAML
/// files"): the file named whole is that row's, the rest stay YAML's.
#[test]
fn another_packs_row_takes_the_yaml_grammar_and_server() {
    let dir = tempfile::tempdir().unwrap();
    let row = "[[language]]\nid = \"dockercompose\"\nname = \"Compose\"\nfile_names = [\"compose.yaml\", \"compose.yml\"]\ngrammar = \"yaml\"\nline_comment = \"# \"\nservers = [\"yaml\"]\n";
    write(dir.path(), "compose", &manifest("compose"), row);
    let loaded = load(&on(&["compose"], &["docker"]), Some(dir.path()), &[]);
    assert!(loaded.refused.is_empty(), "{:?}", loaded.refused);
    let row = loaded.rows.languages.last().unwrap();
    assert_eq!((row.id, row.servers), ("dockercompose", &["yaml"][..]));
    assert_eq!(
        weep_syntax::Language::from_grammar(row.grammar.unwrap()),
        Some(weep_syntax::Language::Yaml)
    );
    // Without the YAML pack there is no such server, and it is refused.
    let loaded = load(
        &on(&["compose"], &["docker", "yaml"]),
        Some(dir.path()),
        &[],
    );
    assert_eq!(loaded.refused.len(), 1);
}

/// A pack installed before WEEP bundled one of its id (the index's Docker):
/// the bundled one is used and nothing is refused; with the bundled one
/// disabled the user's is loaded.
#[test]
fn a_bundled_pack_supersedes_the_users_copy() {
    let dir = tempfile::tempdir().unwrap();
    write(
        dir.path(),
        "docker",
        &manifest("docker"),
        "[[language]]\nid = \"dockerfile\"\nname = \"Mine\"\nfile_names = [\"Dockerfile\"]\n",
    );
    let loaded = load(&on(&["docker"], &[]), Some(dir.path()), &[]);
    assert_eq!(loaded.rows, Rows::bundled(|_| false));
    assert!(loaded.refused.is_empty(), "{:?}", loaded.refused);
    assert_eq!(loaded.superseded, ["docker"]);
    assert!(loaded.user.is_empty());
    let loaded = load(&on(&["docker"], &["docker"]), Some(dir.path()), &[]);
    assert!(loaded.refused.is_empty(), "{:?}", loaded.refused);
    assert!(loaded.superseded.is_empty());
    assert_eq!(loaded.user.len(), 1);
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
        "the language `rust` is taken by the bundled pack rust",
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

/// A user's TOML pack stands in for the bundled one only once that one is
/// disabled.
#[test]
fn a_user_pack_may_replace_a_disabled_bundled_one() {
    let dir = tempfile::tempdir().unwrap();
    let toml = weep_lang::bundled_packs()
        .iter()
        .find(|p| p.id == "toml")
        .unwrap();
    let newer = toml.languages.replace("[\"toml\"]", "[\"toml\", \"tml\"]");
    write(dir.path(), "toml", &manifest("toml"), &newer);
    let loaded = load(&on(&["toml"], &[]), Some(dir.path()), &[]);
    assert_eq!(loaded.superseded, ["toml"]);
    assert_eq!(loaded.rows, Rows::bundled(|_| false));
    let loaded = load(&on(&["toml"], &["toml"]), Some(dir.path()), &[]);
    assert!(loaded.refused.is_empty(), "{:?}", loaded.refused);
    let row = loaded
        .rows
        .languages
        .iter()
        .find(|l| l.id == "toml")
        .unwrap();
    assert_eq!(row.extensions, ["toml", "tml"]);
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
        ["README.md: not part of a pack's folder; left alone"]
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

/// A 0.2.0 part needs a 0.2.0 world: a 0.1.0 pack declaring one is refused.
#[test]
fn a_part_needs_the_world_that_has_it() {
    let host = &["weep:pack@0.1.0", "weep:pack@0.2.0"];
    let m = |world: &str, parts: &str| {
        Manifest::parse(&(manifest("p") + &format!("world = \"{world}\"\nparts = [{parts}]\n")))
            .unwrap()
            .problems(host)
    };
    assert!(m(
        "weep:pack@0.2.0",
        "\"actions\", \"tool\", \"status\", \"settings\", \"code-vision\", \"goto\""
    )
    .is_empty());
    assert!(m("weep:pack@0.1.0", "\"actions\", \"test-runner\"").is_empty());
    let refused = m("weep:pack@0.1.0", "\"actions\", \"tool\"");
    assert_eq!(refused.len(), 1, "{refused:?}");
    assert!(refused[0].contains("tool") && refused[0].contains("weep:pack@0.2.0"));
    assert!(CodePart::Goto.in_world("weep:pack@0.10.0"));
    assert!(!CodePart::Actions.in_world("weep:pack@0.0.9"));
}

#[test]
fn a_switch_writes_one_list() {
    let s = on(&["a", "b"], &["jig"]);
    // A user's pack: joins `enabled` at its end, or leaves it.
    assert_eq!(s.switched("c", false, true), on(&["a", "b", "c"], &["jig"]));
    assert_eq!(s.switched("a", false, false), on(&["b"], &["jig"]));
    assert_eq!(s.switched("a", false, true), on(&["b", "a"], &["jig"]));
    // A bundled pack: leaves `disabled`, or joins it once.
    assert_eq!(s.switched("jig", true, true), on(&["a", "b"], &[]));
    assert_eq!(
        s.switched("c-cpp", true, false),
        on(&["a", "b"], &["jig", "c-cpp"])
    );
    assert_eq!(s.switched("jig", true, false), s);
    assert!(s.on("a", false) && !s.on("c", false));
    assert!(!s.on("jig", true) && s.on("c-cpp", true));
}

/// The test pack with JSON's grammar as Wasm (`tests/packs/wasm-json`).
fn wasm_json() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/packs/wasm-json")
}

/// A copy of `from` in `to`, folders and all.
fn copy(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for entry in fs::read_dir(from).unwrap().flatten() {
        let target = to.join(entry.file_name());
        if entry.path().is_dir() {
            copy(&entry.path(), &target);
        } else {
            fs::copy(entry.path(), target).unwrap();
        }
    }
}

/// The test pack's grammar registered once for the process.
fn jsonw() -> weep_syntax::Language {
    use std::sync::OnceLock;
    static LANGUAGE: OnceLock<weep_syntax::Language> = OnceLock::new();
    *LANGUAGE.get_or_init(|| {
        let loaded =
            weep_syntax::grammars::load("jsonw", &wasm_json().join("grammars/jsonw")).unwrap();
        weep_syntax::grammars::register(loaded).unwrap()
    })
}

#[test]
fn a_packs_wasm_grammar_loads_and_check_pack_says_so() {
    let checked = check_folder(&wasm_json(), &[]);
    assert!(checked.problems.is_empty(), "{:?}", checked.problems);
    assert_eq!(
        checked.notes,
        ["README.md: not part of a pack's folder; left alone"]
    );
    assert_eq!(checked.pack.unwrap().grammars, ["jsonw"]);
    // As a user's pack: its row joins the table, its grammar is compiled.
    let dir = tempfile::tempdir().unwrap();
    copy(&wasm_json(), &dir.path().join("wasm-json"));
    let loaded = load(&on(&["wasm-json"], &[]), Some(dir.path()), &[]);
    assert!(loaded.refused.is_empty(), "{:?}", loaded.refused);
    assert_eq!(loaded.grammars.len(), 1);
    assert_eq!(loaded.grammars[0].name(), "jsonw");
    assert!(loaded.grammars[0].has_folds());
    let row = loaded.rows.languages.last().unwrap();
    assert_eq!((row.id, row.grammar), ("wasm-json", Some("jsonw")));
}

/// The Wasm grammar parses, highlights and folds as the native one does.
#[test]
fn the_wasm_grammar_parses_and_highlights_as_the_native_one() {
    use weep_syntax::{Highlighter, Language, SyntaxTree};
    let wasm = jsonw();
    assert!(wasm.is_pack());
    assert_eq!(wasm.grammar(), "jsonw");
    let sample = r#"{
  "name": "weep",
  "version": 7,
  "ok": true,
  "none": null,
  "list": [1, 2.5, -3e4, "a\n\"b\""],
  "nested": {
    "deep": [
      {"k": false}
    ]
  }
}
"#;
    let native = SyntaxTree::parse(Language::Json, sample).unwrap();
    let packed = SyntaxTree::parse(wasm, sample).unwrap();
    assert_eq!(
        packed.tree().root_node().to_sexp(),
        native.tree().root_node().to_sexp()
    );
    let mut h = Highlighter::new();
    let spans = h.highlight(Language::Json, sample.as_bytes());
    assert!(spans.iter().any(|s| s.attribute == "key.json"));
    assert_eq!(h.highlight(wasm, sample.as_bytes()), spans);
    assert_eq!(
        h.highlight_tree(&packed, sample, 0..sample.len()),
        h.highlight_tree(&native, sample, 0..sample.len())
    );
    assert_eq!(h.highlight_tree(&packed, sample, 0..sample.len()), spans);
    // The brackets' folds, and `folds.scm`'s pairs over several rows.
    let native_folds = native.folds(sample);
    let folds = packed.folds(sample);
    for f in &native_folds {
        assert!(folds.contains(f), "{f:?}");
    }
    let rows: Vec<_> = folds
        .iter()
        .filter(|f| !native_folds.contains(f))
        .map(|f| (f.start_row, f.end_row))
        .collect();
    assert_eq!(rows, [(6, 10), (7, 9)]);
    // An edit, parsed again from the old tree, in another parser kept with
    // the tree; a fork parses on its own.
    let mut edited = packed.fork().unwrap();
    let text = sample.replace("\"weep\"", "\"WEEP!\"");
    let at = sample.find("\"weep\"").unwrap();
    edited.reparse_edited(
        &weep_syntax::InputEdit {
            start_byte: at,
            old_end_byte: at + 6,
            new_end_byte: at + 7,
            start_position: weep_syntax::Point::new(1, 10),
            old_end_position: weep_syntax::Point::new(1, 16),
            new_end_position: weep_syntax::Point::new(1, 17),
        },
        &text,
    );
    assert_eq!(
        edited.tree().root_node().to_sexp(),
        SyntaxTree::parse(Language::Json, &text)
            .unwrap()
            .tree()
            .root_node()
            .to_sexp()
    );
    assert!(packed.errors().is_empty());
    assert!(!SyntaxTree::parse(wasm, "{ \"a\": }")
        .unwrap()
        .errors()
        .is_empty());
    // What is written per grammar is left out: no symbols.
    assert!(packed.symbols(sample).is_empty());
}

/// A broken `.wasm` and broken queries are refused, the file and the place
/// said.
#[test]
fn a_broken_grammar_is_refused_with_its_file_and_place() {
    let dir = tempfile::tempdir().unwrap();
    let pack = dir.path().join("wasm-json");
    copy(&wasm_json(), &pack);
    let grammar = pack.join("grammars/jsonw");
    let problems = || check_folder(&pack, &[]).problems.join("; ");

    fs::write(grammar.join("jsonw.wasm"), b"not wasm").unwrap();
    let said = problems();
    assert!(
        said.contains("the grammar `jsonw` does not load:"),
        "{said}"
    );
    assert!(
        said.contains("jsonw.wasm: not a WebAssembly module"),
        "{said}"
    );
    // A module that names the grammar's function but has none: wasmtime's
    // own words.
    fs::write(
        grammar.join("jsonw.wasm"),
        b"\0asm\x01\0\0\0\x07\x14\x01\x10tree_sitter_json\x00\x00",
    )
    .unwrap();
    let said = problems();
    assert!(said.contains("jsonw.wasm: "), "{said}");
    assert!(said.contains("dylink"), "{said}");
    fs::write(grammar.join("jsonw.wasm"), b"\0asm\x01\0\0\0").unwrap();
    assert!(problems().contains("exports no `tree_sitter_<name>` function"));
    copy(&wasm_json(), &pack);

    fs::write(
        grammar.join("highlights.scm"),
        "(string) @string\n(pair key: (no_such_node) @property)\n",
    )
    .unwrap();
    let said = problems();
    assert!(said.contains("highlights.scm:2:"), "{said}");
    assert!(said.contains("no node type \"no_such_node\""), "{said}");
    fs::write(grammar.join("highlights.scm"), "(string @string\n").unwrap();
    assert!(
        problems().contains("highlights.scm:1:9: a syntax error"),
        "{}",
        problems()
    );
    copy(&wasm_json(), &pack);

    fs::write(grammar.join("folds.scm"), "(object) @region\n").unwrap();
    assert!(problems().contains("folds.scm: no `@fold` capture"));
    fs::write(grammar.join("folds.scm"), "(objekt) @fold\n").unwrap();
    assert!(
        problems().contains("folds.scm:1:2: no node type \"objekt\""),
        "{}",
        problems()
    );
    copy(&wasm_json(), &pack);
    fs::remove_file(grammar.join("highlights.scm")).unwrap();
    assert!(problems().contains("highlights.scm: "));
    copy(&wasm_json(), &pack);
    assert!(check_folder(&pack, &[]).problems.is_empty());
}

/// A grammar's name is neither a bundled grammar's nor another pack's.
#[test]
fn a_taken_grammar_name_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let json = dir.path().join("json-again");
    copy(&wasm_json(), &json);
    fs::write(
        json.join("pack.toml"),
        manifest("json-again").replace("1.0.0", "0.1.0"),
    )
    .unwrap();
    fs::rename(json.join("grammars/jsonw"), json.join("grammars/json")).unwrap();
    fs::rename(
        json.join("grammars/json/jsonw.wasm"),
        json.join("grammars/json/json.wasm"),
    )
    .unwrap();
    fs::write(
        json.join("languages.toml"),
        "[[language]]\nid = \"json-again\"\nname = \"J\"\nextensions = [\"jj\"]\ngrammar = \"json\"\n",
    )
    .unwrap();
    let said = check_folder(&json, &[]).problems.join("; ");
    assert!(
        said.contains("the grammar `json` is taken by a grammar WEEP has"),
        "{said}"
    );
    // Two packs with one grammar's name: the second is refused.
    copy(&wasm_json(), &dir.path().join("wasm-json"));
    let second = dir.path().join("second");
    copy(&wasm_json(), &second);
    fs::write(second.join("pack.toml"), manifest("second")).unwrap();
    fs::write(
        second.join("languages.toml"),
        "[[language]]\nid = \"second\"\nname = \"S\"\nextensions = [\"sj\"]\ngrammar = \"jsonw\"\n",
    )
    .unwrap();
    let loaded = load(&on(&["wasm-json", "second"], &[]), Some(dir.path()), &[]);
    assert_eq!(loaded.refused.len(), 1, "{:?}", loaded.refused);
    assert_eq!(loaded.refused[0].id, "second");
    assert_eq!(
        loaded.refused[0].reasons,
        ["the grammar `jsonw` is taken by the pack wasm-json"]
    );
    // A language naming a grammar no one has.
    fs::write(
        second.join("languages.toml"),
        "[[language]]\nid = \"second\"\nname = \"S\"\nextensions = [\"sj\"]\ngrammar = \"nope\"\n",
    )
    .unwrap();
    let said = check_folder(&second, &[]).problems.join("; ");
    assert!(said.contains("neither WEEP nor the pack has"), "{said}");
}

/// The bundled grammars are as they were, whatever packs bring.
#[test]
fn the_bundled_grammars_are_unchanged() {
    use weep_syntax::Language;
    let names: Vec<&str> = Language::all().iter().map(|l| l.grammar()).collect();
    assert_eq!(
        names,
        [
            "rust",
            "c",
            "cpp",
            "json",
            "toml",
            "markdown",
            "javascript",
            "typescript",
            "tsx",
            "sql",
            "html",
            "css",
            "scss",
            "less",
            "vue",
            "svelte",
            "astro",
            "jig",
            "python",
            "csharp",
            "fsharp",
            "fsharp_signature",
            "razor",
            "go",
            "gomod",
            "gosum",
            "gowork",
            "java",
            "kotlin",
            "groovy",
            "properties",
            "http",
            "yaml",
            "dockerfile",
            "bash",
            "fish",
            "powershell",
            "markdown_inline"
        ]
    );
    let _ = jsonw();
    assert_eq!(Language::from_grammar("json"), Some(Language::Json));
    assert!(Language::all().iter().all(|l| !l.is_pack()));
    // A registered grammar no row of the table names is given to no file.
    assert_eq!(Language::from_grammar("jsonw"), None);
    assert!(weep_syntax::grammars::register(
        weep_syntax::grammars::load("jsonw", &wasm_json().join("grammars/jsonw")).unwrap()
    )
    .unwrap_err()
    .contains("taken by another pack"));
}

/// A pack from outside names its test runners and build tool
/// `<id>:<name>`, the seams' form; its component must have them.
#[test]
fn a_packs_runners_and_build_tool_are_its_own() {
    let dir = tempfile::tempdir().unwrap();
    let rows = |runner: &str, tool: &str| {
        ZIG.replace(
            "servers = [\"zls\"]",
            &format!(
                "servers = [\"zls\"]\ntest_runners = [{{ run_type = \"zig\", runner = \"{runner}\" }}]\nbuild_tool = \"{tool}\"\nmanifests = [\"build.zig\"]"
            ),
        )
    };
    write(
        dir.path(),
        "zig",
        &manifest("zig"),
        &rows("ztest", "zig:build"),
    );
    let loaded = load(&on(&["zig"], &[]), Some(dir.path()), &[]);
    assert_eq!(
        loaded.refused[0].reasons,
        ["the test runner `ztest` is not named `zig:<name>`"]
    );
    write(
        dir.path(),
        "zig",
        &manifest("zig"),
        &rows("zig:ztest", "other:build"),
    );
    let loaded = load(&on(&["zig"], &[]), Some(dir.path()), &[]);
    assert_eq!(
        loaded.refused[0].reasons,
        ["the build tool `other:build` is not named `zig:<name>`"]
    );
    write(
        dir.path(),
        "zig",
        &manifest("zig"),
        &rows("zig:ztest", "zig:build"),
    );
    let loaded = load(&on(&["zig"], &[]), Some(dir.path()), &[]);
    assert!(loaded.refused.is_empty(), "{:?}", loaded.refused);
    let pack = &loaded.user[0];
    assert!(own_part("zig", "zig:ztest") && !own_part("zig", "zig:") && !own_part("zig", "zag:x"));
    // Against what the component has.
    let ztest = vec!["ztest".to_string()];
    assert!(code_problems("zig", &pack.rows, &ztest, true).is_empty());
    let p = code_problems("zig", &pack.rows, &["tap".to_string()], false);
    assert_eq!(p.len(), 2, "{p:?}");
    assert!(p[0].contains("`zig:ztest` is not one the component reads (tap)"));
    assert!(p[1].contains("`zig:build` is named but the component exports none"));
}
