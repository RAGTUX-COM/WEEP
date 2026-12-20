//! Packs with code in the app (`docs/plugins.md`, step 3 joined to step 1):
//! the user's packs `weep_pack::start` loaded with a `pack.wasm`, the one
//! [`weep_plugin::PackHost`] of the process (made on first need, its
//! compiled-form cache under WEEP's cache folder), the action a keymap
//! chord or Goto runs (`<id>:<action>`, [`RunPackAction`]), and the plain
//! logic between a pack's answers and the editor: which actions Goto
//! offers ([`offered`]), what an [`weep_plugin::Outcome`] does
//! ([`steps`]), which failures are said ([`Reported`]).
//!
//! The workspace's side (an instance per pack and workspace, made when
//! one of its actions is first wanted, rule 4) is `workspace/packs.rs`.
//! Without the `plugins` feature `weep_pack` refuses every pack with code,
//! so the list here is empty and nothing below runs.

// Without the host the plain logic is kept, tested, and unused.
#![cfg_attr(not(feature = "plugins"), allow(dead_code))]

use crate::notifications::Level;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use weep_pack::{Capabilities, CodePart};

/// A user's pack with code, as `weep_pack::load` accepted it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CodePack {
    pub id: String,
    /// What notifications call it (the manifest's `name`).
    pub name: String,
    pub component: PathBuf,
    pub capabilities: Capabilities,
    pub parts: Vec<CodePart>,
    /// Its `data/` folder, given only with the `data` capability.
    pub data_dir: Option<PathBuf>,
    /// The languages its rows add: its parts behind the seams wait for a
    /// file of one (rule 4).
    pub languages: Vec<String>,
    /// Its rows, for what they name of its component (`weep_pack::code_problems`).
    pub rows: weep_lang::Rows,
    /// The build tools its rows name, `<id>:<name>`, each with the
    /// language's name and manifests (`weep_plugin::seams::BuildToolRow`).
    pub build_tools: Vec<SeamBuildTool>,
}

/// A build tool a pack's rows name, as the seams take it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SeamBuildTool {
    pub name: String,
    pub title: String,
    pub manifests: Vec<String>,
}

impl CodePack {
    /// Whether it has parts the seams take (a test runner, a build tool,
    /// manifest help), registered once a file of its languages is here.
    pub fn has_seams(&self) -> bool {
        self.parts.iter().any(|p| *p != CodePart::Actions)
    }
}

impl CodePack {
    /// From a loaded pack; `None` for one without code.
    pub fn of(pack: &weep_pack::Pack) -> Option<CodePack> {
        let m = &pack.manifest;
        Some(CodePack {
            id: m.id.clone(),
            name: m.name.clone(),
            component: pack.component()?,
            capabilities: m.capabilities.clone(),
            parts: m.parts.clone(),
            data_dir: pack.data_dir().filter(|_| m.capabilities.data),
            languages: pack
                .rows
                .languages
                .iter()
                .map(|l| l.id.to_string())
                .collect(),
            build_tools: build_tools(&pack.rows),
            rows: pack.rows.clone(),
        })
    }
}

/// The build tools `rows` name, once each, with the first naming
/// language's name and manifests.
pub fn build_tools(rows: &weep_lang::Rows) -> Vec<SeamBuildTool> {
    let mut out: Vec<SeamBuildTool> = Vec::new();
    for l in &rows.languages {
        if let Some(tool) = l.build_tool {
            if !out.iter().any(|t| t.name == tool) {
                out.push(SeamBuildTool {
                    name: tool.to_string(),
                    title: l.name.to_string(),
                    manifests: l.manifests.iter().map(|m| m.to_string()).collect(),
                });
            }
        }
    }
    out
}

static CODE_PACKS: OnceLock<Vec<CodePack>> = OnceLock::new();

/// The worlds this build's host speaks, for `weep_pack::start`: none
/// without the `plugins` feature, which refuses every pack with code.
pub fn worlds() -> &'static [&'static str] {
    #[cfg(feature = "plugins")]
    {
        weep_plugin::WORLDS
    }
    #[cfg(not(feature = "plugins"))]
    {
        &[]
    }
}

/// At start, after `weep_pack::start`: the packs with code of the run.
pub fn set_loaded(loaded: &weep_pack::Loaded) {
    let _ = CODE_PACKS.set(loaded.user.iter().filter_map(CodePack::of).collect());
}

/// The run's packs with code, in the order the user enabled them.
pub fn code_packs() -> &'static [CodePack] {
    CODE_PACKS.get().map_or(&[], Vec::as_slice)
}

pub fn code_pack(id: &str) -> Option<&'static CodePack> {
    code_packs().iter().find(|p| p.id == id)
}

/// `<pack>:<action>` split, each part an id ([`weep_pack::valid_id`]).
pub fn split_action(id: &str) -> Option<(&str, &str)> {
    let (pack, action) = id.split_once(':')?;
    (weep_pack::valid_id(pack) && weep_pack::valid_id(action)).then_some((pack, action))
}

/// Whether `id` names an action of one of `packs` that declares actions:
/// what a keymap entry binds without the pack being started (its actions
/// are known only once it runs; an id it does not have says so then).
pub fn is_pack_action_in(id: &str, packs: &[CodePack]) -> bool {
    split_action(id).is_some_and(|(pack, _)| {
        packs
            .iter()
            .any(|p| p.id == pack && p.parts.contains(&CodePart::Actions))
    })
}

pub fn is_pack_action(id: &str) -> bool {
    is_pack_action_in(id, code_packs())
}

/// A pack's action, from a keymap chord or Goto: the workspace runs it.
#[derive(Clone, Debug, PartialEq, Eq, gpui::Action)]
#[action(namespace = pack, no_json)]
pub struct RunPackAction {
    /// `<pack>:<action>`.
    pub id: String,
}

/// The rows Goto's Actions list adds: each action whose check passes now,
/// as (`<pack>:<action>`, its name). `check` is asked once per action and
/// Goto opening (it has the check's 2-tick budget in the host).
pub fn offered(
    actions: &[(String, String)],
    mut check: impl FnMut(&str) -> bool,
) -> Vec<(String, String)> {
    actions
        .iter()
        .filter(|(id, _)| check(id))
        .cloned()
        .collect()
}

/// One thing an action's outcome does in the app.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step {
    /// The call's document, through its editor: one undo step.
    EditDocument(Vec<(Range<usize>, String)>),
    /// A file open in an editor, through that editor: one undo step.
    EditOpen(PathBuf, Vec<(Range<usize>, String)>),
    /// A toast and a row in the notifications.
    Notify(Level, String, Option<String>),
}

/// What an action's (or a `resume`'s) answer does: the document's edits
/// as one step (refused whole when one leaves its `len` chars), each open
/// file's new text as the edits from `open_text` (its editor's text now)
/// to it, the pack's notices titled with its `name`, the writes that could
/// not be made as errors. Files written to disk are there already.
pub fn steps(
    name: &str,
    edits: Vec<(Range<usize>, String)>,
    document_len: Option<usize>,
    open_writes: Vec<(PathBuf, String)>,
    notices: Vec<String>,
    errors: Vec<String>,
    open_text: impl Fn(&Path) -> Option<String>,
) -> Vec<Step> {
    let mut out = Vec::new();
    if !edits.is_empty() {
        let fits = document_len
            .is_some_and(|len| edits.iter().all(|(r, _)| r.start <= r.end && r.end <= len));
        if fits {
            out.push(Step::EditDocument(edits));
        } else {
            out.push(Step::Notify(
                Level::Error,
                format!("{name}: the edit was not made"),
                Some("it is not inside the document".to_string()),
            ));
        }
    }
    for (path, text) in open_writes {
        match open_text(&path) {
            Some(now) => {
                let (text, _) = weep_format::tool_text(&text);
                let edits = weep_format::minimal_edits(&now, &text);
                if !edits.is_empty() {
                    out.push(Step::EditOpen(path, edits));
                }
            }
            None => out.push(Step::Notify(
                Level::Error,
                format!("{name}: {} was not changed", path.display()),
                Some("its editor was closed".to_string()),
            )),
        }
    }
    for notice in notices {
        out.push(Step::Notify(Level::Info, name.to_string(), Some(notice)));
    }
    for error in errors {
        out.push(Step::Notify(
            Level::Error,
            format!("{name}: a write was not made"),
            Some(error),
        ));
    }
    out
}

/// The packs whose overrun or trap was said this session: one
/// notification per pack, the rest on standard error.
#[derive(Debug, Default)]
pub struct Reported(std::collections::HashSet<String>);

impl Reported {
    /// Whether a failure of `pack` that started its instance again (its
    /// restarts went from `before` to `after`) is to be said now.
    pub fn first(&mut self, pack: &str, before: u32, after: u32) -> bool {
        after > before && self.0.insert(pack.to_string())
    }
}

/// WEEP's cache folder for compiled packs: `weep/packs` under
/// `%LOCALAPPDATA%` on Windows, `~/Library/Caches` on macOS, else
/// `$XDG_CACHE_HOME` or `~/.cache` (as the registries' caches).
pub fn cache_dir(var: impl Fn(&str) -> Option<std::ffi::OsString>) -> Option<PathBuf> {
    let home = || {
        var("HOME")
            .or_else(|| var("USERPROFILE"))
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
    };
    let base = if cfg!(windows) {
        var("LOCALAPPDATA").map(PathBuf::from).or_else(home)?
    } else if cfg!(target_os = "macos") {
        home()?.join("Library").join("Caches")
    } else {
        var("XDG_CACHE_HOME")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .or_else(|| home().map(|h| h.join(".cache")))?
    };
    Some(base.join("weep").join("packs"))
}

/// A pack's folder checked as this build would load it: `check_folder`
/// with the worlds its host speaks, then its component, if any, compiled
/// and compared with the manifest's `parts` and its rows' runners and
/// build tool (`weep --check-pack`, the Plugins tab, an install).
pub fn check_full(folder: &Path) -> weep_pack::Checked {
    let mut checked = weep_pack::check_folder(folder, worlds());
    if let Some(pack) = &checked.pack {
        let (problems, notes) = check_component(pack);
        checked.problems.extend(problems);
        checked.notes.extend(notes);
    }
    checked
}

/// `weep --check-pack`'s look at a component: compiled (nothing cached),
/// its parts compared with the manifest's `parts`. Problems, then notes.
#[cfg(feature = "plugins")]
pub fn check_component(pack: &weep_pack::Pack) -> (Vec<String>, Vec<String>) {
    let Some(code) = CodePack::of(pack) else {
        return (Vec::new(), Vec::new());
    };
    let bytes = match std::fs::read(&code.component) {
        Ok(bytes) => bytes,
        Err(e) => {
            return (
                vec![format!("{}: {e}", code.component.display())],
                Vec::new(),
            )
        }
    };
    let host = match weep_plugin::PackHost::new(None) {
        Ok(host) => host,
        Err(e) => return (vec![format!("no pack host: {e}")], Vec::new()),
    };
    let setup = weep_plugin::Setup {
        capabilities: code.capabilities.clone(),
        ..weep_plugin::Setup::new(&code.id)
    };
    match host.load(&bytes, setup) {
        Ok(loaded) => {
            let mut problems = weep_pack::part_problems(&code.parts, &loaded.parts());
            problems.extend(weep_pack::code_problems(
                &code.id,
                &pack.rows,
                loaded.dialects(),
                loaded.has_build_tool(),
            ));
            let mut notes: Vec<String> = loaded
                .actions()
                .iter()
                .map(|a| format!("action {} ({})", a.id, a.name))
                .collect();
            notes.extend(loaded.dialects().iter().map(|d| format!("test runner {d}")));
            notes.extend(
                loaded
                    .tools()
                    .iter()
                    .map(|t| format!("tool {} ({})", t.id, t.title)),
            );
            (problems, notes)
        }
        Err(e) => (
            vec![format!("{}: {e}", weep_pack::layout::COMPONENT)],
            Vec::new(),
        ),
    }
}

#[cfg(not(feature = "plugins"))]
pub fn check_component(_pack: &weep_pack::Pack) -> (Vec<String>, Vec<String>) {
    (Vec::new(), Vec::new())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pack(id: &str, parts: &[CodePart]) -> CodePack {
        CodePack {
            id: id.into(),
            name: id.into(),
            component: PathBuf::from("/p/pack.wasm"),
            capabilities: Capabilities::default(),
            parts: parts.to_vec(),
            data_dir: None,
            languages: Vec::new(),
            build_tools: Vec::new(),
            rows: weep_lang::Rows::default(),
        }
    }

    #[test]
    fn pack_action_ids() {
        let packs = [
            pack("sample", &[CodePart::Actions]),
            pack("tap", &[CodePart::TestRunner]),
        ];
        assert!(is_pack_action_in("sample:word-count", &packs));
        // A pack with no actions, one not enabled, a Fleet id, a bad id.
        for id in [
            "tap:run",
            "other:x",
            "goto/action",
            "sample:",
            "sample:a b",
            "sample:a:b",
        ] {
            assert!(!is_pack_action_in(id, &packs), "{id}");
        }
        assert_eq!(split_action("a:b"), Some(("a", "b")));
    }

    #[test]
    fn goto_offers_what_passes_its_check() {
        let actions = vec![
            ("p:one".to_string(), "One".to_string()),
            ("p:two".to_string(), "Two".to_string()),
        ];
        let mut asked = Vec::new();
        let rows = offered(&actions, |id| {
            asked.push(id.to_string());
            id == "p:two"
        });
        assert_eq!(rows, [("p:two".to_string(), "Two".to_string())]);
        assert_eq!(asked, ["p:one", "p:two"], "each asked once");
    }

    #[test]
    fn an_outcome_as_editor_operations() {
        let open = |p: &Path| (p == Path::new("/w/b.txt")).then(|| "one\ntwo\n".to_string());
        let s = steps(
            "Sample",
            vec![(0..3, "ONE".into()), (4..4, "!".into())],
            Some(7),
            vec![
                (PathBuf::from("/w/b.txt"), "one\r\nTWO\r\n".into()),
                (PathBuf::from("/w/b.txt"), "one\ntwo\n".into()),
                (PathBuf::from("/w/gone.txt"), "x".into()),
            ],
            vec!["3 words".into()],
            vec!["c.txt changed meanwhile".into()],
            open,
        );
        assert_eq!(
            s,
            [
                Step::EditDocument(vec![(0..3, "ONE".into()), (4..4, "!".into())]),
                // The CRLF answer as the buffer holds text; the unchanged
                // one makes no step.
                Step::EditOpen(PathBuf::from("/w/b.txt"), vec![(4..7, "TWO".into())]),
                Step::Notify(
                    Level::Error,
                    "Sample: /w/gone.txt was not changed".into(),
                    Some("its editor was closed".into())
                ),
                Step::Notify(Level::Info, "Sample".into(), Some("3 words".into())),
                Step::Notify(
                    Level::Error,
                    "Sample: a write was not made".into(),
                    Some("c.txt changed meanwhile".into())
                ),
            ]
        );
        // Edits past the document's end, or with no document, change nothing.
        for len in [Some(2), None] {
            let s = steps(
                "P",
                vec![(0..3, "x".into())],
                len,
                Vec::new(),
                Vec::new(),
                Vec::new(),
                |_| None,
            );
            assert!(
                matches!(&s[..], [Step::Notify(Level::Error, _, _)]),
                "{s:?}"
            );
        }
    }

    #[test]
    fn an_overrun_is_said_once_per_pack() {
        let mut r = Reported::default();
        assert!(!r.first("a", 0, 0), "no restart, nothing to say");
        assert!(r.first("a", 0, 1));
        assert!(!r.first("a", 1, 2));
        assert!(r.first("b", 3, 4));
    }

    #[test]
    fn the_cache_folder() {
        let var = |pairs: &'static [(&'static str, &'static str)]| {
            move |k: &str| {
                pairs
                    .iter()
                    .find(|(n, _)| *n == k)
                    .map(|(_, v)| std::ffi::OsString::from(v))
            }
        };
        if cfg!(target_os = "linux") {
            assert_eq!(
                cache_dir(var(&[("XDG_CACHE_HOME", "/c"), ("HOME", "/h")])),
                Some(PathBuf::from("/c/weep/packs"))
            );
            assert_eq!(
                cache_dir(var(&[("HOME", "/h")])),
                Some(PathBuf::from("/h/.cache/weep/packs"))
            );
            assert_eq!(cache_dir(var(&[])), None);
        }
    }
}
