//! Packs as data (`docs/plugins.md`, step 1), free of gpui: a pack's folder
//! and manifest, the rows of its `languages.toml` checked against the table
//! (ids, claims, settings keys), which packs are enabled, and the table put
//! together at start from the bundled packs and the user's.
//!
//! - **Where packs are.** Bundled packs are compiled in (`packs/` at the
//!   repository's root, through `weep_lang::bundled_packs`). A user's packs
//!   are folders `packs/<id>/` in WEEP's config folder ([`user_packs_dir`]).
//!   Nothing is ever read from a workspace's `.weep/` or `.fleet/` as a
//!   pack.
//! - **Enabled by the user alone** ([`Selection`]): `weep.packs.enabled`
//!   and `weep.packs.disabled` from the user's own settings; a workspace's
//!   `weep.packs.recommended` is only reported ([`recommended`]).
//! - **Code.** A pack with code has a `pack.wasm`, a `world` and the
//!   `parts` it exports. It loads when the world is one of the `worlds`
//!   the caller's host speaks (the app passes `weep_plugin::WORLDS` with
//!   the `plugins` feature, none without); its component is the host's to
//!   compile and compare with `parts` ([`part_problems`]). This crate never
//!   runs it, and has no wasmtime. Grammars, snippets, themes and keymaps
//!   in a pack's folder are not read yet; [`check_folder`] says so.
//! - **Capabilities** ([`Capabilities`]) and the id rule ([`valid_id`])
//!   live here, for the manifest and the host alike.

mod capabilities;
mod claims;
mod manifest;

use std::path::{Path, PathBuf};

pub use capabilities::{valid_id, Capabilities};
pub use claims::{reserved_ids, Owned};
pub use manifest::{part_problems, CodePart, Manifest};
use weep_lang::{parse_rows, Part, Rows};

/// A pack's folder (`docs/plugins.md`, "The pack format").
pub mod layout {
    /// The manifest.
    pub const MANIFEST: &str = "pack.toml";
    /// The rows: languages, servers, formatters.
    pub const LANGUAGES: &str = "languages.toml";
    /// `grammars/<name>/`: a grammar as `.wasm` with its queries (step 2).
    pub const GRAMMARS: &str = "grammars";
    pub const SNIPPETS: &str = "snippets";
    pub const THEMES: &str = "themes";
    pub const KEYMAPS: &str = "keymaps";
    /// The component, for a pack with code (step 3).
    pub const COMPONENT: &str = "pack.wasm";
    /// The pack's own data (the `data` capability).
    pub const DATA: &str = "data";
    /// What a pack's folder may hold; anything else is noted and left.
    pub const ALL: &[&str] = &[
        MANIFEST, LANGUAGES, GRAMMARS, SNIPPETS, THEMES, KEYMAPS, COMPONENT, DATA,
    ];
}

/// A pack as read.
#[derive(Clone, Debug)]
pub struct Pack {
    pub manifest: Manifest,
    pub rows: Rows,
    /// Its folder; `None` for a bundled pack.
    pub folder: Option<PathBuf>,
}

impl Pack {
    /// Its component's file, for a pack with code.
    pub fn component(&self) -> Option<PathBuf> {
        self.manifest.world.as_ref()?;
        Some(self.folder.as_ref()?.join(layout::COMPONENT))
    }

    /// Its own data folder, for the `data` capability.
    pub fn data_dir(&self) -> Option<PathBuf> {
        Some(self.folder.as_ref()?.join(layout::DATA))
    }
}

/// A pack that is not loaded, and why.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Refusal {
    /// The pack's id (as enabled, or its folder's name).
    pub id: String,
    pub reasons: Vec<String>,
}

impl std::fmt::Display for Refusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "the pack {} is not loaded: {}",
            self.id,
            self.reasons.join("; ")
        )
    }
}

/// The folder of the user's packs: `packs/` in WEEP's config folder.
pub fn user_packs_dir() -> Option<PathBuf> {
    Some(weep_settings::weep_config_dir()?.join("packs"))
}

/// Which packs are enabled: the user's own settings, never a workspace's.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Selection {
    /// `weep.packs.enabled`: user packs, in the order they claim rows.
    pub enabled: Vec<String>,
    /// `weep.packs.disabled`: bundled packs left out.
    pub disabled: Vec<String>,
}

impl Selection {
    /// From the user's settings: `Settings::load`'s (WEEP's file over
    /// Fleet's), never one with a workspace's keys laid over it.
    pub fn from_user(user: &weep_settings::Settings) -> Selection {
        Selection {
            enabled: user.weep_packs_enabled(),
            disabled: user.weep_packs_disabled(),
        }
    }

    /// Whether the bundled pack `id` is on: unless the user disabled it.
    pub fn bundled_on(&self, id: &str) -> bool {
        !self.disabled.iter().any(|d| d == id)
    }
}

/// The packs a workspace's own settings recommend (`weep.packs.recommended`
/// in `layer`, `weep_settings::workspace::read`'s keys) that are not
/// enabled: what a notification may say. It enables nothing.
pub fn recommended(
    layer: &serde_json::Map<String, serde_json::Value>,
    on: &Selection,
) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for id in weep_settings::workspace::weep_packs_recommended(layer) {
        let bundled = weep_lang::bundled_packs().iter().any(|p| p.id == id);
        let enabled = if bundled {
            on.bundled_on(&id)
        } else {
            on.enabled.contains(&id)
        };
        if valid_id(&id) && !enabled && !out.contains(&id) {
            out.push(id);
        }
    }
    out
}

/// Reads the pack in `folder`: its manifest and rows, each checked on its
/// own (the table is [`claims`]'). A pack with code is read when its world
/// is one of `worlds` (none: this build runs no pack code). `Err` holds
/// every reason it is refused.
pub fn read_folder(folder: &Path, worlds: &[&str]) -> Result<Pack, Vec<String>> {
    let mut reasons = Vec::new();
    let manifest_path = folder.join(layout::MANIFEST);
    let manifest = match std::fs::read_to_string(&manifest_path) {
        Ok(text) => match Manifest::parse(&text) {
            Ok(m) => Some(m),
            Err(e) => {
                reasons.push(format!("{}: {}", layout::MANIFEST, e.trim_end()));
                None
            }
        },
        Err(e) => {
            reasons.push(format!("no {} ({e})", layout::MANIFEST));
            None
        }
    };
    if let Some(m) = &manifest {
        reasons.extend(m.problems(worlds));
        let name = folder.file_name().and_then(|n| n.to_str()).unwrap_or("");
        if name != m.id {
            reasons.push(format!(
                "the id `{}` is not the folder's name `{name}`",
                m.id
            ));
        }
    }
    let has_component = folder.join(layout::COMPONENT).is_file();
    match manifest.as_ref().map(|m| m.world.is_some()) {
        Some(true) if !has_component => {
            reasons.push(format!("it names a world but has no {}", layout::COMPONENT))
        }
        Some(false) if has_component => {
            reasons.push(format!("it has {} but names no world", layout::COMPONENT))
        }
        _ => {}
    }
    let rows = match std::fs::read_to_string(folder.join(layout::LANGUAGES)) {
        Ok(text) => match parse_rows(&text) {
            Ok(rows) => rows,
            Err(e) => {
                reasons.push(format!("{}: {}", layout::LANGUAGES, e.trim_end()));
                Rows::default()
            }
        },
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Rows::default(),
        Err(e) => {
            reasons.push(format!("{}: {e}", layout::LANGUAGES));
            Rows::default()
        }
    };
    match manifest {
        Some(manifest) if reasons.is_empty() => Ok(Pack {
            manifest,
            rows,
            folder: Some(folder.to_path_buf()),
        }),
        _ => Err(reasons),
    }
}

/// What a pack's folder holds that this WEEP does not read yet, or at all.
pub fn notes(folder: &Path) -> Vec<String> {
    let mut out = Vec::new();
    let Ok(entries) = std::fs::read_dir(folder) else {
        return out;
    };
    let mut names: Vec<String> = entries
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .collect();
    names.sort();
    for name in names {
        let why = match name.as_str() {
            layout::MANIFEST | layout::LANGUAGES | layout::COMPONENT => continue,
            layout::GRAMMARS => "not read yet: a pack's own grammars come with step 2",
            layout::SNIPPETS | layout::THEMES | layout::KEYMAPS => "not read from a pack yet",
            layout::DATA => "the pack's own data, for its code",
            _ => "not part of a pack's folder; left alone",
        };
        out.push(format!("{name}: {why}"));
    }
    out
}

/// The bundled table as owned parts: WEEP's own rows and each bundled pack
/// that `on` keeps, in the table's order.
fn bundled_owned(on: impl Fn(&str) -> bool) -> (Vec<Owned>, Vec<Refusal>) {
    let mut owned = Vec::new();
    let mut refused = Vec::new();
    for part in weep_lang::bundled_parts() {
        match part {
            Part::Rust {
                languages,
                servers,
                formatters,
            } => owned.push(Owned {
                owner: "WEEP's own rows".to_string(),
                rows: Rows {
                    languages: languages.to_vec(),
                    servers: servers.to_vec(),
                    formatters: formatters.to_vec(),
                },
            }),
            Part::Pack(pack) if on(pack.id) => {
                let manifest = Manifest::parse(pack.manifest).map_err(|e| vec![e]);
                let problems = match &manifest {
                    Ok(m) if m.id != pack.id => vec![format!("its manifest's id is `{}`", m.id)],
                    // Bundled packs are data: no world is spoken for them.
                    Ok(m) => m.problems(&[]),
                    Err(e) => e.clone(),
                };
                if !problems.is_empty() {
                    refused.push(Refusal {
                        id: pack.id.to_string(),
                        reasons: problems,
                    });
                    continue;
                }
                match parse_rows(pack.languages) {
                    Ok(rows) => owned.push(Owned {
                        owner: format!("the bundled pack {}", pack.id),
                        rows,
                    }),
                    Err(e) => refused.push(Refusal {
                        id: pack.id.to_string(),
                        reasons: vec![e],
                    }),
                }
            }
            Part::Pack(_) => {}
        }
    }
    (owned, refused)
}

/// The table with the packs `on` selects: the bundled ones it keeps, then
/// each user pack it enables found in `user_dir`, in its order, each
/// checked against what came before it. A pack with code loads when its
/// world is one of `worlds`. A pack that fails is left out and said in
/// [`Loaded::refused`].
pub fn load(on: &Selection, user_dir: Option<&Path>, worlds: &[&str]) -> Loaded {
    let (mut owned, mut refused) = bundled_owned(|id| on.bundled_on(id));
    let mut user = Vec::new();
    let reserved = reserved_ids();
    let mut done: Vec<&str> = Vec::new();
    for id in &on.enabled {
        if done.contains(&id.as_str()) {
            continue;
        }
        done.push(id);
        let bundled = weep_lang::bundled_packs().iter().any(|p| p.id == *id);
        let folder = user_dir.map(|d| d.join(id));
        let has_folder = folder.as_ref().is_some_and(|f| f.is_dir());
        if bundled && !has_folder {
            // A bundled pack listed as enabled: it is, unless disabled.
            continue;
        }
        let refuse = |reasons: Vec<String>| Refusal {
            id: id.clone(),
            reasons,
        };
        if !valid_id(id) {
            refused.push(refuse(vec![format!(
                "{id:?} is not ASCII letters, digits and `-`"
            )]));
            continue;
        }
        if bundled && on.bundled_on(id) {
            refused.push(refuse(vec![format!(
                "the bundled pack {id} has this id; list it in weep.packs.disabled to use this one"
            )]));
            continue;
        }
        if reserved.contains(id) {
            refused.push(refuse(vec![format!(
                "`{id}` is the first part of settings keys WEEP has"
            )]));
            continue;
        }
        let Some(folder) = folder.filter(|_| has_folder) else {
            refused.push(refuse(vec![format!(
                "no folder packs/{id} in WEEP's config folder"
            )]));
            continue;
        };
        let pack = match read_folder(&folder, worlds) {
            Ok(pack) => pack,
            Err(reasons) => {
                refused.push(refuse(reasons));
                continue;
            }
        };
        let problems = claims::problems(id, &pack.rows, &owned, false);
        if !problems.is_empty() {
            refused.push(refuse(problems));
            continue;
        }
        owned.push(Owned {
            owner: format!("the pack {id}"),
            rows: pack.rows.clone(),
        });
        user.push(pack);
    }
    let mut rows = Rows::default();
    for o in owned {
        rows.extend(o.rows);
    }
    Loaded {
        rows,
        user,
        refused,
    }
}

/// The table [`load`] put together.
#[derive(Clone, Debug)]
pub struct Loaded {
    /// The whole table, bundled rows first.
    pub rows: Rows,
    /// The user's packs that are loaded.
    pub user: Vec<Pack>,
    /// The packs that are not, and why.
    pub refused: Vec<Refusal>,
}

/// At start, before anything reads the language table: the packs the
/// user's own settings select, from WEEP's config folder, made the table
/// for the run (`weep_lang::install`). `worlds` are those the app's host
/// speaks. A change takes effect at the next start.
pub fn start(
    user: &weep_settings::Settings,
    worlds: &[&str],
) -> Result<Loaded, weep_lang::AlreadyInUse> {
    let loaded = load(
        &Selection::from_user(user),
        user_packs_dir().as_deref(),
        worlds,
    );
    weep_lang::install(loaded.rows.clone())?;
    Ok(loaded)
}

/// What `weep --check-pack <folder>` finds: the pack as it would load
/// beside every bundled pack, or why it would not.
#[derive(Clone, Debug)]
pub struct Checked {
    pub pack: Option<Pack>,
    /// Why it would be refused; empty when it would load.
    pub problems: Vec<String>,
    /// What it holds that is not read, what it asks for.
    pub notes: Vec<String>,
}

/// Checks the pack in `folder` as a user's pack: its manifest, its rows,
/// its ids against the bundled table (without the bundled pack of the same
/// id, which it can only stand in for once that one is disabled). Its
/// component, if any, is the host's to check (`weep --check-pack` does).
pub fn check_folder(folder: &Path, worlds: &[&str]) -> Checked {
    let mut notes = notes(folder);
    let pack = match read_folder(folder, worlds) {
        Ok(pack) => pack,
        Err(problems) => {
            return Checked {
                pack: None,
                problems,
                notes,
            }
        }
    };
    let id = pack.manifest.id.clone();
    let mut problems = Vec::new();
    if reserved_ids().contains(&id) {
        problems.push(format!(
            "`{id}` is the first part of settings keys WEEP has"
        ));
    }
    let bundled = weep_lang::bundled_packs().iter().any(|p| p.id == id);
    if bundled {
        notes.push(format!(
            "the bundled pack {id} has this id: this one loads only with it in weep.packs.disabled"
        ));
    }
    let (owned, _) = bundled_owned(|b| b != id);
    problems.extend(claims::problems(&id, &pack.rows, &owned, false));
    let caps = &pack.manifest.capabilities;
    for grant in caps.grants() {
        notes.push(format!("asks to {grant}"));
    }
    Checked {
        pack: Some(pack),
        problems,
        notes,
    }
}

#[cfg(test)]
mod tests;
