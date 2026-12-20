//! Packs taking effect while WEEP runs (`docs/plugins.md`, "What is
//! live"): a pack enabled, disabled, installed, updated or removed changes
//! the run at once, with no restart.
//!
//! Every time the settings are applied (`settings::apply`: a switch in the
//! Plugins tab, the settings file edited by hand) [`follow`] compares what
//! the table was made with (the user's own selection and the enabled
//! packs' folders on disk, [`Key`]) with what they are now; when they
//! differ the packs are loaded again (`weep_pack::reload`: a new language
//! table, a new generation, the old rows still whole for what holds them;
//! new grammars registered), the packs with code set again
//! (`pack_host::set_loaded`), and every workspace told
//! (`Workspace::packs_reloaded`): what a pack that went shows and runs is
//! taken away (its instance dropped with its processes, its tools, status
//! items, code vision, settings page and its parts behind the seams), and
//! when the rows changed, the documents' languages are detected again, the
//! servers of rows that went or changed are stopped and the index is read
//! again, which starts what the new rows and packs bring (rule 4: once a
//! file of their language is here).
//!
//! A new version that asks for more than the user granted
//! (`weep_pack::Loaded::widened`) is turned off here, its id taken out of
//! `weep.packs.enabled`, and said.

use crate::settings::AppSettings;
use crate::workspace::Workspace;
use gpui::App;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use weep_pack::Selection;

/// A file of a pack's folder as it is on disk: its path in the folder,
/// size and time.
pub type FileStamp = (PathBuf, u64, Option<std::time::SystemTime>);

/// What the table was made with: the user's own selection and each
/// enabled user pack's folder as it was on disk.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Key {
    pub selection: Selection,
    pub folders: Vec<(String, Vec<FileStamp>)>,
}

/// Every file of a pack's folder but its own `data/` (which the pack
/// writes while it runs), sorted; a link is not followed. At most a few
/// thousand entries are looked at.
pub fn folder_stamp(folder: &Path) -> Vec<FileStamp> {
    let mut out = Vec::new();
    let mut stack = vec![PathBuf::new()];
    while let Some(rel) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(folder.join(&rel)) else {
            continue;
        };
        for entry in entries.flatten() {
            if out.len() >= 4096 {
                break;
            }
            let path = rel.join(entry.file_name());
            if path == Path::new(weep_pack::layout::DATA) {
                continue;
            }
            let Ok(meta) = std::fs::symlink_metadata(entry.path()) else {
                continue;
            };
            if meta.is_dir() {
                stack.push(path);
            } else {
                out.push((path, meta.len(), meta.modified().ok()));
            }
        }
    }
    out.sort();
    out
}

impl Key {
    /// Now: the selection, and the folders in `user_dir` of the packs it
    /// enables (a missing one stamped empty).
    pub fn now(selection: Selection, user_dir: Option<&Path>) -> Key {
        let folders = selection
            .enabled
            .iter()
            .map(|id| {
                let stamp = user_dir
                    .filter(|_| weep_pack::valid_id(id))
                    .map(|d| folder_stamp(&d.join(id)))
                    .unwrap_or_default();
                (id.clone(), stamp)
            })
            .collect();
        Key { selection, folders }
    }
}

/// What a load changed, for each workspace.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Change {
    /// The language table's rows differ.
    pub rows: bool,
    /// Packs with code that went or changed (their instances, tools,
    /// status items, code vision, pages and seams go).
    pub gone: Vec<String>,
}

impl Change {
    /// Between the packs with code before and after, and whether the rows
    /// changed.
    pub fn between(
        before: &[crate::pack_host::CodePack],
        after: &[crate::pack_host::CodePack],
        rows: bool,
    ) -> Change {
        let gone = before
            .iter()
            .filter(|b| !after.contains(b))
            .map(|b| b.id.clone())
            .collect();
        Change { rows, gone }
    }

    pub fn is_empty(&self) -> bool {
        !self.rows && self.gone.is_empty()
    }
}

/// The key the current table was made with; `None` until the first apply
/// of the settings, which takes the start's.
static APPLIED: Mutex<Option<Key>> = Mutex::new(None);

/// At start, once `weep_pack::start` made the table: what it was made with,
/// which the first change is compared with.
pub fn started(selection: Selection, loaded: &weep_pack::Loaded) {
    let key = Key::now(selection, weep_pack::user_packs_dir().as_deref());
    *APPLIED.lock().unwrap_or_else(|e| e.into_inner()) = Some(key);
    *WIDENED_AT_START.lock().unwrap_or_else(|e| e.into_inner()) =
        loaded.widened.iter().map(|(id, _)| id.clone()).collect();
}

/// The packs the start refused for asking more than was granted.
static WIDENED_AT_START: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// Once the settings are there: the packs the start refused for asking
/// more than was granted are turned off (their ids taken out of
/// `weep.packs.enabled`), so turning one on again is the user's grant. The
/// first window says so with the start's refusals.
pub fn turn_off_widened(cx: &mut App) {
    let ids = std::mem::take(&mut *WIDENED_AT_START.lock().unwrap_or_else(|e| e.into_inner()));
    for id in ids {
        crate::plugins_view::switch(&id, false, false, cx);
    }
}

/// The packs follow the settings and the packs' folders: loaded again when
/// either changed since the table was made. Called by `settings::apply`.
pub fn follow(cx: &mut App) {
    let Some(app) = cx.try_global::<AppSettings>() else {
        return;
    };
    let user = app.settings.clone();
    let now = Key::now(
        Selection::from_user(&user),
        weep_pack::user_packs_dir().as_deref(),
    );
    {
        let mut applied = APPLIED.lock().unwrap_or_else(|e| e.into_inner());
        match applied.as_ref() {
            // Not set at start (no table made there): this one is taken
            // as the start's.
            None => {
                *applied = Some(now);
                return;
            }
            Some(key) if *key == now => return,
            Some(_) => *applied = Some(now.clone()),
        }
    }
    reload(&user, now.selection, cx);
}

/// The packs loaded again whatever the key says (an install or a removal
/// that `follow` would also see; said here at once).
pub fn reload_now(cx: &mut App) {
    *APPLIED.lock().unwrap_or_else(|e| e.into_inner()) = Some(Key::default());
    follow(cx);
}

fn reload(user: &weep_settings::Settings, selection: Selection, cx: &mut App) {
    let before_code = crate::pack_host::code_packs();
    let before_rows = (
        weep_lang::languages().to_vec(),
        weep_lang::servers().to_vec(),
        weep_lang::formatters::FORMATTERS.to_vec(),
    );
    let refused_before = crate::plugins_view::at_start().refused;
    let loaded = weep_pack::reload(user, crate::pack_host::worlds());
    crate::pack_host::set_loaded(&loaded);
    for refused in &loaded.refused {
        eprintln!("weep: {refused}");
    }
    let rows = before_rows.0[..] != *weep_lang::languages()
        || before_rows.1[..] != *weep_lang::servers()
        || before_rows.2[..] != *weep_lang::formatters::FORMATTERS;
    let change = Change::between(before_code, crate::pack_host::code_packs(), rows);
    crate::plugins_view::set_at_start(crate::plugins_view::AtStart::from_loaded(
        selection, &loaded,
    ));
    // The seams are the process's: a pack that went leaves them once.
    crate::workspace::packs_gone_globally(&change.gone, cx);
    let widened: Vec<String> = loaded.widened.iter().map(|(id, _)| id.clone()).collect();
    // What is refused now that was not: said, as at start.
    let new_refusals: Vec<weep_pack::Refusal> = loaded
        .refused
        .iter()
        .filter(|r| !refused_before.contains(r) && !widened.contains(&r.id))
        .cloned()
        .collect();
    let names: Vec<(String, String)> = loaded
        .widened
        .iter()
        .map(|(id, _)| (id.clone(), manifest_name(id).unwrap_or_else(|| id.clone())))
        .collect();
    cx.defer(move |cx| {
        // Turned off (a settings write, which follows again).
        for (id, _) in &names {
            crate::plugins_view::switch(id, false, false, cx);
        }
        // A pack's actions bound from `keymap.json`, or no longer.
        crate::keymap::reload(cx);
        let mut first = true;
        for window in cx.windows() {
            let Some(window) = window.downcast::<Workspace>() else {
                continue;
            };
            let change = change.clone();
            let said = first;
            first = false;
            let names = names.clone();
            let refusals = new_refusals.clone();
            let _ = window.update(cx, |w, _, cx| {
                w.packs_reloaded(&change, cx);
                if said {
                    // Said once, in the first window.
                    w.tell_reload(&names, &refusals, cx);
                }
            });
        }
        cx.refresh_windows();
    });
}

/// A user's pack's name, from its manifest.
fn manifest_name(id: &str) -> Option<String> {
    let dir = weep_pack::user_packs_dir()?;
    let text = std::fs::read_to_string(dir.join(id).join(weep_pack::layout::MANIFEST)).ok()?;
    Some(weep_pack::Manifest::parse(&text).ok()?.name)
}

/// The words of a pack turned off because its new version asks for more.
pub fn widened_words(name: &str) -> (String, String) {
    (
        format!("{name} was turned off"),
        "Its new version asks for more than you granted. See what it asks for in \
         Plugins, and enable it again there."
            .to_string(),
    )
}

/// What an install says: a new pack is off; an update keeps its on or off
/// unless it asks for more, which leaves it off.
pub fn installed_words(done: &weep_pack::install::Installed, cx: &App) -> (String, String) {
    let name = &done.manifest.name;
    let on = crate::plugins_view::selection_now(cx).on(&done.id, false);
    installed_text(
        name,
        &done.manifest.version,
        done.updated,
        done.widens(),
        on,
    )
}

/// [`installed_words`] as plain words: `on`, whether it was on before.
pub fn installed_text(
    name: &str,
    version: &str,
    updated: bool,
    widens: bool,
    on: bool,
) -> (String, String) {
    match (updated, widens, on) {
        (false, _, _) => (
            format!("Installed {name} {version}"),
            "It is off: turn it on in Plugins.".into(),
        ),
        (true, true, _) => (
            format!("Updated {name} to {version}"),
            "It asks for more than before, so it is off: see what it asks for in Plugins, \
             and turn it on there."
                .into(),
        ),
        (true, false, true) => (
            format!("Updated {name} to {version}"),
            "It is on, as it was; the new version is in use now.".into(),
        ),
        (true, false, false) => (
            format!("Updated {name} to {version}"),
            "It is off, as it was.".into(),
        ),
    }
}

/// What a switch says: the change is made at once.
pub fn switched_words(name: &str, on: bool) -> String {
    if on {
        format!("{name} is on")
    } else {
        format!("{name} is off")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_changes_with_the_selection_and_the_enabled_folders_files() {
        let dir = tempfile::tempdir().unwrap();
        let user = dir.path();
        std::fs::create_dir_all(user.join("zig/grammars/zig")).unwrap();
        std::fs::create_dir_all(user.join("zig/data")).unwrap();
        std::fs::write(user.join("zig/pack.toml"), "a").unwrap();
        std::fs::write(user.join("zig/grammars/zig/zig.wasm"), "w").unwrap();
        let on = |enabled: &[&str], disabled: &[&str]| Selection {
            enabled: enabled.iter().map(|s| s.to_string()).collect(),
            disabled: disabled.iter().map(|s| s.to_string()).collect(),
        };
        let key = Key::now(on(&["zig"], &[]), Some(user));
        let files: Vec<&Path> = key.folders[0].1.iter().map(|f| f.0.as_path()).collect();
        assert_eq!(
            files,
            [Path::new("grammars/zig/zig.wasm"), Path::new("pack.toml")]
        );
        assert_eq!(key, Key::now(on(&["zig"], &[]), Some(user)));
        // The pack's own data is not its version.
        std::fs::write(user.join("zig/data/state"), "x").unwrap();
        assert_eq!(key, Key::now(on(&["zig"], &[]), Some(user)));
        // An update in place.
        std::fs::write(user.join("zig/pack.toml"), "ab").unwrap();
        assert_ne!(key, Key::now(on(&["zig"], &[]), Some(user)));
        // A switch, of a user's pack or a bundled one.
        let key = Key::now(on(&["zig"], &[]), Some(user));
        assert_ne!(key, Key::now(on(&[], &[]), Some(user)));
        assert_ne!(key, Key::now(on(&["zig"], &["rust"]), Some(user)));
        // A pack not enabled is not looked at; a bad id is never a path.
        std::fs::create_dir_all(user.join("other")).unwrap();
        let other = Key::now(on(&["../zig"], &[]), Some(user));
        assert!(other.folders[0].1.is_empty());
    }

    #[test]
    fn a_change_names_the_packs_with_code_that_went_or_changed() {
        let pack = |id: &str, caps: bool| crate::pack_host::CodePack {
            id: id.into(),
            name: id.into(),
            component: PathBuf::from("/p/pack.wasm"),
            capabilities: weep_pack::Capabilities {
                read_document: caps,
                ..Default::default()
            },
            parts: vec![weep_pack::CodePart::Actions],
            data_dir: None,
            languages: Vec::new(),
            rows: weep_lang::Rows::default(),
            build_tools: Vec::new(),
        };
        let before = [pack("a", false), pack("b", false)];
        let after = [pack("b", true), pack("c", false)];
        let change = Change::between(&before, &after, false);
        assert_eq!(change.gone, ["a", "b"]);
        assert!(!change.is_empty());
        assert!(Change::between(&before, &before, false).is_empty());
        assert!(!Change::between(&before, &before, true).is_empty());
    }

    #[test]
    fn an_install_says_whether_the_pack_is_on() {
        assert_eq!(
            installed_text("Zig", "0.2.0", false, false, true),
            (
                "Installed Zig 0.2.0".to_string(),
                "It is off: turn it on in Plugins.".to_string()
            )
        );
        assert!(installed_text("Zig", "0.3.0", true, true, true)
            .1
            .contains("asks for more"));
        assert!(installed_text("Zig", "0.3.0", true, false, true)
            .1
            .contains("in use now"));
        assert_eq!(
            installed_text("Zig", "0.3.0", true, false, false).0,
            "Updated Zig to 0.3.0"
        );
    }

    #[test]
    fn the_words_say_the_change_is_made_now() {
        assert_eq!(switched_words("Zig", true), "Zig is on");
        assert_eq!(switched_words("Zig", false), "Zig is off");
        assert_eq!(widened_words("Zig").0, "Zig was turned off");
    }
}
