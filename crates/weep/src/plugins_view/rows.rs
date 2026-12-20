//! The Plugins page's rows as plain data (`docs/plugins.md`, step 4): the
//! bundled packs first, then the user's, each with what it gives, what it
//! asks for in plain words, whether it is on in the user's settings now and
//! whether it is in this run's table, and why one failed. Also the words of
//! the start's notifications and when a workspace's recommendation was
//! said. Tested here; `plugins_view.rs` draws them.

use std::path::{Path, PathBuf};
use weep_pack::{Capabilities, Manifest, Refusal, Selection};

/// What the packs were at start: the selection the table was made with,
/// the user's packs it loaded and the ones it refused. The table is made
/// once a run (`weep_pack::start`), so a switch changes the settings and
/// shows here as "at the next start".
#[derive(Clone, Debug, Default)]
pub struct AtStart {
    pub selection: Selection,
    pub loaded_user: Vec<String>,
    pub refused: Vec<Refusal>,
}

impl AtStart {
    pub fn from_loaded(selection: Selection, loaded: &weep_pack::Loaded) -> AtStart {
        AtStart {
            selection,
            loaded_user: loaded.user.iter().map(|p| p.manifest.id.clone()).collect(),
            refused: loaded.refused.clone(),
        }
    }

    fn refusal(&self, id: &str) -> Option<&Refusal> {
        self.refused.iter().find(|r| r.id == id)
    }
}

/// One thing a pack asks for, in the page's words; `warn` for what a user
/// should weigh (a program that runs anything, the network).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ask {
    pub words: String,
    pub warn: bool,
}

/// A row of the page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PackRow {
    pub id: String,
    pub name: String,
    pub version: String,
    pub description: Option<String>,
    pub bundled: bool,
    /// A user's pack's folder.
    pub folder: Option<PathBuf>,
    /// On in the user's settings now.
    pub on: bool,
    /// In this run's table.
    pub loaded: bool,
    /// What it gives: a line per kind of row.
    pub gives: Vec<String>,
    pub asks: Vec<Ask>,
    /// Why it is not loaded (this run's refusal), or why it would not be
    /// (its folder's check, for a pack not loaded).
    pub problems: Vec<String>,
}

/// The capabilities in plain words (`docs/plugins.md`, "Capabilities").
/// `processes` lists its programs; a shell or an interpreter among them
/// says it may run any program.
pub fn capability_words(caps: &Capabilities) -> Vec<Ask> {
    let mut out = Vec::new();
    let mut ask = |words: String, warn: bool| out.push(Ask { words, warn });
    if caps.read_document {
        ask("Read the document it is asked about".into(), false);
    }
    if caps.edit_document {
        ask("Edit that document, as one undo step".into(), false);
    }
    if caps.read_workspace {
        ask("Read the files of the workspace".into(), false);
    }
    if caps.write_workspace {
        ask("Change the files of the workspace".into(), false);
    }
    if caps.data {
        ask("Keep data in its own folder".into(), false);
    }
    if !caps.processes.is_empty() {
        let list = caps.processes.join(", ");
        if caps.may_run_any_program() {
            ask(format!("Run programs: {list}; may run any program"), true);
        } else {
            ask(format!("Run programs: {list}"), false);
        }
    }
    if caps.network {
        ask("Reach the network (never granted)".into(), true);
    }
    if out.is_empty() {
        out.push(Ask {
            words: "Nothing: it is data only".into(),
            warn: false,
        });
    }
    out
}

/// What a pack's rows give: languages, servers and formatters by name.
pub fn gives(rows: &weep_lang::Rows) -> Vec<String> {
    let line = |label: &str, names: Vec<&str>| {
        (!names.is_empty()).then(|| format!("{label}: {}", names.join(", ")))
    };
    [
        line("Languages", rows.languages.iter().map(|l| l.name).collect()),
        line("Servers", rows.servers.iter().map(|s| s.name).collect()),
        line(
            "Formatters",
            rows.formatters.iter().map(|f| f.name).collect(),
        ),
    ]
    .into_iter()
    .flatten()
    .collect()
}

/// Every row: the bundled packs in the table's order, then the user's
/// folders by name, then ids the user enabled that have no folder.
/// `now` is the user's selection as the settings say now.
pub fn rows(now: &Selection, start: &AtStart, user_dir: Option<&Path>) -> Vec<PackRow> {
    let mut out: Vec<PackRow> = weep_lang::bundled_packs()
        .iter()
        .map(|b| bundled_row(b, now, start))
        .collect();
    let folders = user_dir
        .map(weep_pack::install::user_folders)
        .unwrap_or_default();
    for name in &folders {
        let folder = user_dir.map(|d| d.join(name));
        out.push(user_row(name, folder, now, start));
    }
    for id in &now.enabled {
        let bundled = weep_lang::bundled_packs().iter().any(|b| b.id == *id);
        if !bundled && !folders.contains(id) && !out.iter().any(|r| r.id == *id) {
            out.push(user_row(id, None, now, start));
        }
    }
    out
}

fn bundled_row(b: &weep_lang::Bundled, now: &Selection, start: &AtStart) -> PackRow {
    let manifest = Manifest::parse(b.manifest).unwrap_or_default();
    let rows = weep_lang::parse_rows(b.languages).unwrap_or_default();
    let refusal = start.refusal(b.id);
    PackRow {
        id: b.id.to_string(),
        name: if manifest.name.is_empty() {
            b.id.to_string()
        } else {
            manifest.name.clone()
        },
        version: manifest.version.clone(),
        description: manifest.description.clone(),
        bundled: true,
        folder: None,
        on: now.bundled_on(b.id),
        loaded: start.selection.bundled_on(b.id) && refusal.is_none(),
        gives: gives(&rows),
        asks: capability_words(&manifest.capabilities),
        problems: refusal.map(|r| r.reasons.clone()).unwrap_or_default(),
    }
}

fn user_row(id: &str, folder: Option<PathBuf>, now: &Selection, start: &AtStart) -> PackRow {
    let loaded = start.loaded_user.iter().any(|u| u == id);
    let checked = folder.as_deref().map(weep_pack::check_folder);
    let pack = checked.as_ref().and_then(|c| c.pack.as_ref());
    let manifest = pack.map(|p| p.manifest.clone()).or_else(|| {
        let text = std::fs::read_to_string(folder.as_ref()?.join("pack.toml")).ok()?;
        Manifest::parse(&text).ok()
    });
    let problems = match (start.refusal(id), &checked) {
        (Some(r), _) => r.reasons.clone(),
        (None, _) if loaded => Vec::new(),
        (None, Some(c)) => c.problems.clone(),
        (None, None) => vec![format!("no folder packs/{id} in WEEP's config folder")],
    };
    let m = manifest.unwrap_or_default();
    PackRow {
        id: id.to_string(),
        name: if m.name.trim().is_empty() {
            id.to_string()
        } else {
            m.name.clone()
        },
        version: m.version.clone(),
        description: m.description.clone(),
        bundled: false,
        folder,
        on: now.on(id, false),
        loaded,
        gives: pack.map(|p| gives(&p.rows)).unwrap_or_default(),
        asks: capability_words(&m.capabilities),
        problems,
    }
}

/// The rows a search leaves, by index: the text in the name, the id or the
/// description, case aside. An empty query leaves all.
pub fn filter(rows: &[PackRow], query: &str) -> Vec<usize> {
    let q = query.trim().to_lowercase();
    rows.iter()
        .enumerate()
        .filter(|(_, r)| {
            q.is_empty()
                || r.name.to_lowercase().contains(&q)
                || r.id.to_lowercase().contains(&q)
                || r.description
                    .as_deref()
                    .is_some_and(|d| d.to_lowercase().contains(&q))
        })
        .map(|(i, _)| i)
        .collect()
}

/// The line under a row's name (the place of Fleet's vendor): its version
/// and id, or that it failed.
pub fn subtitle(row: &PackRow) -> String {
    if !row.problems.is_empty() && (row.on || row.loaded) {
        return "Not loaded".to_string();
    }
    match (row.version.is_empty(), row.name == row.id) {
        (true, _) => row.id.clone(),
        (false, true) => row.version.clone(),
        (false, false) => format!("{} · {}", row.version, row.id),
    }
}

/// What a switched pack waits for: the table is made once a run.
pub fn pending(row: &PackRow) -> Option<&'static str> {
    match (row.on, row.loaded) {
        (true, false) if row.problems.is_empty() => Some("On at the next start of WEEP"),
        (false, true) => Some("Off at the next start of WEEP"),
        _ => None,
    }
}

/// The notification for a pack refused at start: title and text.
pub fn refusal_words(r: &Refusal) -> (String, String) {
    (
        format!("The pack {} is not loaded", r.id),
        r.reasons.join("\n"),
    )
}

/// The notification for a workspace's recommendation (`ids` not on).
pub fn recommended_words(ids: &[String]) -> String {
    match ids {
        [one] => format!("This workspace recommends the pack {one}, which is not on"),
        _ => format!(
            "This workspace recommends the packs {}, which are not on",
            ids.join(", ")
        ),
    }
}

/// The line a recommendation is remembered by: the workspace's root and
/// the ids, so a new recommendation is said again.
pub fn said_key(root: &Path, ids: &[String]) -> String {
    let mut ids = ids.to_vec();
    ids.sort();
    format!("{}\t{}", root.display(), ids.join(","))
}

/// Whether `key` is among the lines of `said`; if not, the text to write
/// with it added.
pub fn mark_said(said: &str, key: &str) -> Option<String> {
    if said.lines().any(|l| l == key) {
        None
    } else {
        Some(format!("{said}{key}\n"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn caps(text: &str) -> Capabilities {
        Manifest::parse(&format!(
            "id = \"a\"\nname = \"A\"\nversion = \"1.0.0\"\n[capabilities]\n{text}"
        ))
        .unwrap()
        .capabilities
    }

    #[test]
    fn capabilities_in_plain_words() {
        let none = capability_words(&Capabilities::default());
        assert_eq!(none.len(), 1);
        assert!(none[0].words.contains("data only") && !none[0].warn);
        let some = capability_words(&caps(
            "readDocument = true\nwriteWorkspace = true\nprocesses = [\"zig\", \"zls\"]",
        ));
        let words: Vec<&str> = some.iter().map(|a| a.words.as_str()).collect();
        assert_eq!(
            words,
            [
                "Read the document it is asked about",
                "Change the files of the workspace",
                "Run programs: zig, zls"
            ]
        );
        assert!(some.iter().all(|a| !a.warn));
        let shell = capability_words(&caps("processes = [\"git\", \"bash\"]"));
        assert_eq!(
            shell[0].words,
            "Run programs: git, bash; may run any program"
        );
        assert!(shell[0].warn);
    }

    #[test]
    fn the_bundled_packs_come_first_then_the_users() {
        let tmp = tempfile::tempdir().unwrap();
        let user = tmp.path();
        std::fs::create_dir_all(user.join("zig")).unwrap();
        std::fs::write(
            user.join("zig/pack.toml"),
            "id = \"zig\"\nname = \"Zig\"\nversion = \"0.2.0\"\n[capabilities]\nprocesses = [\"zig\"]\n",
        )
        .unwrap();
        std::fs::write(
            user.join("zig/languages.toml"),
            "[[language]]\nid = \"zig\"\nname = \"Zig\"\nextensions = [\"zig\"]\n",
        )
        .unwrap();
        std::fs::create_dir_all(user.join(".installing-1")).unwrap();
        let now = Selection {
            enabled: vec!["zig".into(), "gone".into()],
            disabled: vec!["jig".into()],
        };
        let start = AtStart::default();
        let all = rows(&now, &start, Some(user));
        let ids: Vec<&str> = all.iter().map(|r| r.id.as_str()).collect();
        assert_eq!(ids, ["c-cpp", "jig", "zig", "gone"]);
        let cpp = &all[0];
        assert!(cpp.bundled && cpp.on && cpp.loaded && cpp.problems.is_empty());
        assert!(
            cpp.gives[0].starts_with("Languages: C, C++"),
            "{:?}",
            cpp.gives
        );
        assert_eq!(cpp.gives[1], "Servers: clangd");
        // Disabled now, loaded at start: off at the next start.
        assert_eq!(pending(&all[1]), Some("Off at the next start of WEEP"));
        let zig = &all[2];
        assert!(!zig.bundled && zig.on && !zig.loaded && zig.problems.is_empty());
        assert_eq!(zig.gives, ["Languages: Zig"]);
        assert_eq!(zig.asks[0].words, "Run programs: zig");
        assert_eq!(pending(zig), Some("On at the next start of WEEP"));
        assert_eq!(subtitle(zig), "0.2.0 · zig");
        let gone = &all[3];
        assert!(gone.problems[0].contains("no folder"));
        assert_eq!(subtitle(gone), "Not loaded");
        assert_eq!(pending(gone), None);
        assert_eq!(filter(&all, "ZI"), [2]);
        assert_eq!(filter(&all, "clang"), [0], "the description");
        assert_eq!(filter(&all, "nothing"), Vec::<usize>::new());
        assert_eq!(filter(&all, " ").len(), 4);
    }

    #[test]
    fn a_refusal_at_start_is_the_rows_reason() {
        let start = AtStart {
            selection: Selection::default(),
            loaded_user: vec![],
            refused: vec![Refusal {
                id: "jig".into(),
                reasons: vec!["it claims jig".into(), "and more".into()],
            }],
        };
        let all = rows(&Selection::default(), &start, None);
        let jig = all.iter().find(|r| r.id == "jig").unwrap();
        assert!(!jig.loaded && jig.on);
        assert_eq!(jig.problems, ["it claims jig", "and more"]);
        assert_eq!(pending(jig), None, "the reason says it");
        let (title, text) = refusal_words(&start.refused[0]);
        assert_eq!(title, "The pack jig is not loaded");
        assert_eq!(text, "it claims jig\nand more");
    }

    #[test]
    fn a_recommendation_is_said_once_per_workspace_and_list() {
        let one = said_key(Path::new("/w"), &["b".into(), "a".into()]);
        assert_eq!(one, "/w\ta,b");
        let text = mark_said("", &one).unwrap();
        assert_eq!(mark_said(&text, &one), None);
        assert!(mark_said(&text, &said_key(Path::new("/w"), &["c".into()])).is_some());
        assert_eq!(
            recommended_words(&["zig".into()]),
            "This workspace recommends the pack zig, which is not on"
        );
        assert_eq!(
            recommended_words(&["a".into(), "b".into()]),
            "This workspace recommends the packs a, b, which are not on"
        );
    }
}
