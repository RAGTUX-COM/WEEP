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
//!   runs it and needs no wasmtime for it (only its optional
//!   `wasm-grammars` brings one, tree-sitter's). Snippets, themes and keymaps in a
//!   pack's folder are not read yet; [`check_folder`] says so.
//! - **Capabilities** ([`Capabilities`]) and the id rule ([`valid_id`])
//!   live here, for the manifest and the host alike.
//! - **Grammars** (step 2): each `grammars/<name>/` is a tree-sitter grammar
//!   as Wasm with its queries (`weep_syntax::grammars`), compiled when the
//!   pack loads and registered at [`start`]. Its name may be neither a
//!   bundled grammar's nor another pack's.

mod capabilities;
mod claims;
pub mod granted;
pub mod install;
mod manifest;
pub mod shown;

use std::path::{Path, PathBuf};

pub use capabilities::{valid_id, Capabilities, Grant};
pub use claims::{code_problems, own_part, reserved_ids, Owned};
pub use granted::Granted;
pub use manifest::{part_problems, CodePart, Install, IntoFolder, Manifest, MANAGERS};
use weep_lang::{parse_rows, Part, Rows};

/// A pack's folder (`docs/plugins.md`, "The pack format").
pub mod layout {
    /// The manifest.
    pub const MANIFEST: &str = "pack.toml";
    /// The rows: languages, servers, formatters.
    pub const LANGUAGES: &str = "languages.toml";
    /// `grammars/<name>/`: a grammar as `<name>.wasm` with its queries
    /// (step 2, `weep_syntax::grammars`).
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
    /// The names of its grammars' folders (`grammars/<name>/`), sorted.
    pub grammars: Vec<String>,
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

    /// Whether pack `id` is on: a bundled one unless disabled, a user's
    /// one when enabled.
    pub fn on(&self, id: &str, bundled: bool) -> bool {
        if bundled {
            self.bundled_on(id)
        } else {
            self.enabled.iter().any(|e| e == id)
        }
    }

    /// The selection with pack `id` switched `on` or off (the Plugins
    /// page's switch): a bundled pack leaves or joins `disabled`, a user's
    /// pack joins `enabled` at its end or leaves it. Each list keeps its
    /// other ids in their order.
    pub fn switched(&self, id: &str, bundled: bool, on: bool) -> Selection {
        let mut out = self.clone();
        let list = if bundled {
            &mut out.disabled
        } else {
            &mut out.enabled
        };
        list.retain(|x| x != id);
        if on != bundled {
            list.push(id.to_string());
        }
        out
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
    let grammars = grammar_names(folder, &mut reasons);
    match manifest {
        Some(manifest) if reasons.is_empty() => Ok(Pack {
            manifest,
            rows,
            grammars,
            folder: Some(folder.to_path_buf()),
        }),
        _ => Err(reasons),
    }
}

/// The folders in `grammars/`, sorted; what else is there is a reason.
fn grammar_names(folder: &Path, reasons: &mut Vec<String>) -> Vec<String> {
    let Ok(entries) = std::fs::read_dir(folder.join(layout::GRAMMARS)) else {
        return Vec::new();
    };
    let mut names = Vec::new();
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if !entry.path().is_dir() {
            reasons.push(format!(
                "{}/{name}: not a grammar's folder",
                layout::GRAMMARS
            ));
        } else if !weep_syntax::grammars::is_grammar_name(&name) {
            reasons.push(format!(
                "{}/{name}: a grammar's name is ASCII letters, digits, `_` and `-`",
                layout::GRAMMARS
            ));
        } else {
            names.push(name);
        }
    }
    names.sort();
    names
}

/// Compiles `pack`'s grammars with their queries. `taken`: the grammars
/// other packs brought, by name, with their pack's id. `Err` holds every
/// reason one did not load.
pub fn load_grammars(
    pack: &Pack,
    taken: &[(String, String)],
) -> Result<Vec<weep_syntax::grammars::Loaded>, Vec<String>> {
    load_grammars_with(pack, taken, false)
}

/// [`load_grammars`]; with `reuse`, a grammar registered already from the
/// same files is left out (nothing to compile or register again).
fn load_grammars_with(
    pack: &Pack,
    taken: &[(String, String)],
    reuse: bool,
) -> Result<Vec<weep_syntax::grammars::Loaded>, Vec<String>> {
    let Some(folder) = &pack.folder else {
        return Ok(Vec::new());
    };
    let mut loaded = Vec::new();
    let mut reasons = Vec::new();
    for name in &pack.grammars {
        if weep_syntax::Language::all()
            .iter()
            .any(|l| l.grammar() == name)
        {
            reasons.push(format!(
                "the grammar `{name}` is taken by a grammar WEEP has"
            ));
            continue;
        }
        if let Some((_, owner)) = taken.iter().find(|(n, _)| n == name) {
            reasons.push(format!("the grammar `{name}` is taken by the pack {owner}"));
            continue;
        }
        let dir = folder.join(layout::GRAMMARS).join(name);
        if reuse && weep_syntax::grammars::is_current(name, &dir) {
            // Registered already, from these files (a pack loaded again
            // while WEEP runs): nothing to compile or register.
            continue;
        }
        match weep_syntax::grammars::load(name, &dir) {
            Ok(grammar) => loaded.push(grammar),
            Err(e) => reasons.push(format!("the grammar `{name}` does not load: {e}")),
        }
    }
    if reasons.is_empty() {
        Ok(loaded)
    } else {
        Err(reasons)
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
            layout::GRAMMARS => continue,
            layout::SNIPPETS | layout::THEMES | layout::KEYMAPS => "not read from a pack yet",
            layout::DATA => "the pack's own data, for its code",
            _ => "not part of a pack's folder; left alone",
        };
        out.push(format!("{name}: {why}"));
    }
    out
}

/// What `--check-pack` says of a pack's grammars that loaded: what each
/// holds that is not read, its captures that paint nothing, one no row
/// names.
fn grammar_notes(pack: &Pack, grammars: &[weep_syntax::grammars::Loaded]) -> Vec<String> {
    use weep_syntax::grammars as g;
    let mut out = Vec::new();
    let Some(folder) = &pack.folder else {
        return out;
    };
    for grammar in grammars {
        let name = grammar.name();
        let dir = folder.join(layout::GRAMMARS).join(name);
        let mut files: Vec<String> = std::fs::read_dir(&dir)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        files.sort();
        for file in files {
            let read = file == g::wasm_file(name) || file == g::HIGHLIGHTS || file == g::FOLDS;
            if g::UNREAD.contains(&file.as_str()) {
                out.push(format!("grammars/{name}/{file}: not read by WEEP"));
            } else if !read && !file.starts_with("LICENSE") && !file.starts_with("README") {
                out.push(format!(
                    "grammars/{name}/{file}: not part of a grammar's folder; left alone"
                ));
            }
        }
        let unmapped = grammar.unmapped_captures();
        if !unmapped.is_empty() {
            out.push(format!(
                "grammars/{name}/{}: captures with no Fleet key paint nothing: @{}",
                g::HIGHLIGHTS,
                unmapped.join(", @")
            ));
        }
        if !pack.rows.languages.iter().any(|l| l.grammar == Some(name)) {
            out.push(format!(
                "the grammar `{name}` is named by no language of the pack"
            ));
        }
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
                let rows = match weep_lang::bundled_rows(pack.id).expect("a bundled pack") {
                    Ok(rows) => rows,
                    Err(e) => {
                        refused.push(Refusal {
                            id: pack.id.to_string(),
                            reasons: vec![e],
                        });
                        continue;
                    }
                };
                // Checked as any pack, but for its keys and native names:
                // a pack that names a disabled pack's rows (the
                // frameworks' the web pack's servers) is refused, saying
                // which pack it needs.
                let mut problems = claims::problems(pack.id, &rows, &owned, true, &[]);
                if !problems.is_empty() {
                    problems.extend(needs(&rows, &owned, &on));
                    refused.push(Refusal {
                        id: pack.id.to_string(),
                        reasons: problems,
                    });
                    continue;
                }
                owned.push(Owned {
                    owner: format!("the bundled pack {}", pack.id),
                    rows,
                });
            }
            Part::Pack(_) => {}
        }
    }
    (owned, refused)
}

/// The bundled packs left out (by `on`, or refused) whose servers `rows`
/// name and `owned` lacks, as reasons: "it needs the bundled pack web,
/// which is not loaded".
fn needs(rows: &Rows, owned: &[Owned], on: &impl Fn(&str) -> bool) -> Vec<String> {
    let known = |s: &str| {
        rows.servers.iter().any(|x| x.id == s)
            || owned
                .iter()
                .any(|o| o.rows.servers.iter().any(|x| x.id == s))
    };
    let named: Vec<&str> = rows
        .languages
        .iter()
        .flat_map(|l| l.servers.iter().copied())
        .chain(rows.formatters.iter().filter_map(|f| match f.runs {
            weep_lang::formatters::Runs::Server { server, .. } => Some(server),
            weep_lang::formatters::Runs::Cli(_) => None,
        }))
        .filter(|s| !known(s))
        .collect();
    weep_lang::bundled_packs()
        .iter()
        .filter(|p| {
            weep_lang::bundled_rows(p.id)
                .and_then(Result::ok)
                .is_some_and(|r| r.servers.iter().any(|s| named.contains(&s.id)))
        })
        .map(|p| {
            if on(p.id) {
                format!("it needs the bundled pack {}, which is not loaded", p.id)
            } else {
                format!(
                    "it needs the bundled pack {}, which is disabled (weep.packs.disabled)",
                    p.id
                )
            }
        })
        .collect()
}

/// The table with the packs `on` selects: the bundled ones it keeps, then
/// each user pack it enables found in `user_dir`, in its order, each
/// checked against what came before it. A pack with code loads when its
/// world is one of `worlds`. A pack that fails is left out and said in
/// [`Loaded::refused`].
pub fn load(on: &Selection, user_dir: Option<&Path>, worlds: &[&str]) -> Loaded {
    load_granted(on, user_dir, worlds, None)
}

/// [`load`], with what the user granted each pack (`granted`): an
/// enabled pack that asks for more than its record is refused and said in
/// [`Loaded::widened`] (the caller turns it off); one with no record is
/// said in [`Loaded::to_grant`] (the caller records it).
pub fn load_granted(
    on: &Selection,
    user_dir: Option<&Path>,
    worlds: &[&str],
    granted: Option<&Granted>,
) -> Loaded {
    let mut widened = Vec::new();
    let mut to_grant = Vec::new();
    let mut superseded = Vec::new();
    let (mut owned, mut refused) = bundled_owned(|id| on.bundled_on(id));
    let mut user = Vec::new();
    let mut grammars = Vec::new();
    // The grammars the user's packs brought so far, with their pack's id.
    let mut taken: Vec<(String, String)> = Vec::new();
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
            // Installed before WEEP bundled a pack of this id (the pack
            // index's Docker, before 0.9): nothing failed, the bundled one
            // is there in its place.
            superseded.push(id.clone());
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
        if let Some(granted) = granted {
            let caps = &pack.manifest.capabilities;
            let more = granted.more(id, caps);
            if !more.is_empty() {
                refused.push(refuse(vec![format!(
                    "this version asks for more than when it was enabled ({}); \
                     it stays off until it is enabled again",
                    more.join("; ")
                )]));
                widened.push((id.clone(), caps.clone()));
                continue;
            }
            if granted.of(id).is_none() {
                to_grant.push((id.clone(), caps.clone()));
            }
        }
        let problems = claims::problems(id, &pack.rows, &owned, false, &pack.grammars);
        if !problems.is_empty() {
            refused.push(refuse(problems));
            continue;
        }
        match load_grammars_with(&pack, &taken, true) {
            Ok(loaded) => grammars.extend(loaded),
            Err(reasons) => {
                refused.push(refuse(reasons));
                continue;
            }
        }
        taken.extend(pack.grammars.iter().map(|g| (g.clone(), id.clone())));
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
        grammars,
        refused,
        superseded,
        widened,
        to_grant,
    }
}

/// The table [`load`] put together.
#[derive(Debug)]
pub struct Loaded {
    /// The whole table, bundled rows first.
    pub rows: Rows,
    /// The user's packs that are loaded.
    pub user: Vec<Pack>,
    /// Their grammars, compiled, for [`start`] to register.
    pub grammars: Vec<weep_syntax::grammars::Loaded>,
    /// The packs that are not, and why.
    pub refused: Vec<Refusal>,
    /// Enabled user packs whose id a bundled pack has that is on: the
    /// bundled one is used, the user's copy left alone.
    pub superseded: Vec<String>,
    /// Enabled packs refused because this version asks for more than the
    /// user granted ([`load_granted`]), with what it asks for now: they
    /// are turned off, and what they ask for recorded as seen.
    pub widened: Vec<(String, Capabilities)>,
    /// Enabled packs with no record, with what they ask for: recorded.
    pub to_grant: Vec<(String, Capabilities)>,
}

/// At start, before anything reads the language table: the packs the
/// user's own settings select, from WEEP's config folder, made the table
/// for the run (`weep_lang::install`), their grammars registered
/// (`weep_syntax::grammars::register`; [`Loaded::grammars`] is left empty).
/// `worlds` are those the app's host speaks. What the user granted each
/// pack is read from, and written to, [`Granted::file`].
pub fn start(
    user: &weep_settings::Settings,
    worlds: &[&str],
) -> Result<Loaded, weep_lang::AlreadyInUse> {
    let mut loaded = select(user, worlds);
    weep_lang::install(loaded.rows.clone())?;
    register_grammars(&mut loaded, weep_syntax::grammars::register);
    Ok(loaded)
}

/// While WEEP runs (a pack enabled, disabled, installed, updated or
/// removed): the packs loaded again as [`start`] loads them, the table made
/// again (`weep_lang::replace`, a new generation; the old rows stay valid
/// for what holds them), new grammars registered and a changed one
/// replacing its old self (`register_again`). A grammar whose files did
/// not change is kept as it was, compiled once.
pub fn reload(user: &weep_settings::Settings, worlds: &[&str]) -> Loaded {
    let mut loaded = select(user, worlds);
    weep_lang::replace(loaded.rows.clone());
    register_grammars(&mut loaded, weep_syntax::grammars::register_again);
    loaded
}

/// The packs the user's own settings select, with the records of what was
/// granted brought up to date.
fn select(user: &weep_settings::Settings, worlds: &[&str]) -> Loaded {
    let file = Granted::file();
    let mut granted = file.as_deref().map(Granted::read).unwrap_or_default();
    let loaded = load_granted(
        &Selection::from_user(user),
        user_packs_dir().as_deref(),
        worlds,
        Some(&granted),
    );
    if let Some(file) = file.filter(|_| !loaded.to_grant.is_empty() || !loaded.widened.is_empty()) {
        // A widened pack's new asks are recorded as seen: it is turned off
        // now, and enabling it again (by hand or in the Plugins tab) is
        // the user's grant.
        for (id, caps) in loaded.to_grant.iter().chain(&loaded.widened) {
            granted.grant(id, caps);
        }
        if let Err(e) = granted.write(&file) {
            eprintln!("weep: {}: {e}", file.display());
        }
    }
    loaded
}

fn register_grammars(
    loaded: &mut Loaded,
    register: fn(weep_syntax::grammars::Loaded) -> Result<weep_syntax::Language, String>,
) {
    for grammar in std::mem::take(&mut loaded.grammars) {
        let name = grammar.name().to_string();
        if let Err(reason) = register(grammar) {
            // `load` refused a taken name already: not reached.
            loaded.refused.push(Refusal {
                id: format!("of the grammar {name}"),
                reasons: vec![reason],
            });
        }
    }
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
    problems.extend(claims::problems(
        &id,
        &pack.rows,
        &owned,
        false,
        &pack.grammars,
    ));
    match load_grammars(&pack, &[]) {
        Ok(grammars) => notes.extend(grammar_notes(&pack, &grammars)),
        Err(reasons) => problems.extend(reasons),
    }
    let caps = &pack.manifest.capabilities;
    for grant in caps.grants() {
        notes.push(format!("asks: {}", grant.words));
    }
    Checked {
        pack: Some(pack),
        problems,
        notes,
    }
}

#[cfg(test)]
mod tests;
