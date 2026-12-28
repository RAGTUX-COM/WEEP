//! Helix mode in the app (WEEP's own `weep.helix.enabled`, off by default):
//! `weep-helix`'s engine in vim mode's place. The two share one path
//! through the app, the engine speaking weep-vim's keys and effects: the
//! view's side is `editor/vim.rs` (the state holds either engine's view),
//! the workspace's `workspace/vim.rs` (the interceptor, the effects, the
//! status bar). Here is what differs:
//!
//! - **Which acts**: one modal mode at a time, Helix mode with both
//!   switched on (`weep_settings::helix::modal`), said once ([`tick`]).
//! - **The keys**: a keystroke as the engine's [`Key`] with Alt kept
//!   ([`key_of`]: Helix's `Alt-s`, `Alt-;`, `Alt-C`), and where it goes
//!   ([`route`]): a plain key to the engine, or in insert mode to the text
//!   input; an Alt chord to the engine only where the keymaps bind it; a
//!   Ctrl chord only when `weep.helix.ctrlKeys` (else
//!   `HELIX_CTRL_CHORDS`) names it, but every one while a prompt is open.
//! - **The config**: a Helix `config.toml`'s `[keys]` tables and the
//!   `[editor]` options the engine has ([`config_file`]):
//!   `weep.helix.configFile` if set, else `helix.toml` in WEEP's config
//!   folder, else Helix's own `~/.config/helix/config.toml` for its `[keys]`
//!   alone; read at the start and whenever it changes, never written. What
//!   it names that WEEP lacks is said once a load.
//! - **The state**: the engine's registers and prompt histories in
//!   `helix-state` in WEEP's config folder (`weep.helix.persistState`), by
//!   vim mode's rules (`vim_rc::Kept`): read the first time the mode is on,
//!   written at the quit and once a minute while it changed, and only by a
//!   run that read it.
//! - **The tree**: [`Tree`], the document's syntax nodes and symbols as
//!   the engine's [`weep_helix::Syntax`].
//!
//! With the setting off nothing here runs.

use crate::settings::AppSettings;
use crate::vim::Route;
use crate::vim_rc::{expand, shown, stamp, Kept, Notice};
use gpui::{App, BorrowAppContext, Global, Keystroke};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::time::SystemTime;
use weep_helix::{Helix, Key, KeyCode, ObjectKind, Wants};
use weep_settings::helix::{BOTH_MODES_NOTICE, HELIX_CTRL_CHORDS};
use weep_syntax::symbols::{Symbol, SymbolKind};
use weep_vim::Mode;

/// The one [`Helix`] of the app: registers, keymaps, options.
#[derive(Default)]
pub struct HelixGlobal {
    pub helix: Helix,
}

impl Global for HelixGlobal {}

/// Whether Helix mode is the modal mode in use, read live.
pub fn enabled(cx: &App) -> bool {
    cx.try_global::<AppSettings>()
        .is_some_and(|s| s.settings.helix_acts())
}

/// Takes the global for `f`, made the first time it is asked for.
pub fn with<R>(cx: &mut App, f: impl FnOnce(&mut Helix, &mut App) -> R) -> R {
    if !cx.has_global::<HelixGlobal>() {
        cx.set_global(HelixGlobal::default());
    }
    cx.update_global::<HelixGlobal, R>(|g, cx| f(&mut g.helix, cx))
}

/// `weep.helix.keyHints`: the popup of a pending key's continuations.
pub fn key_hints(cx: &App) -> bool {
    cx.try_global::<AppSettings>()
        .is_some_and(|s| s.settings.weep_helix_key_hints())
}

/// The Ctrl chords Helix mode takes from the keymap.
pub fn ctrl_chords(cx: &App) -> Vec<char> {
    cx.try_global::<AppSettings>()
        .and_then(|s| s.settings.weep_helix_ctrl_keys())
        .unwrap_or_else(|| HELIX_CTRL_CHORDS.to_vec())
}

/// The char Shift makes of `c` on a US layout: on macOS and Windows an Alt
/// chord comes with no typed char, only its key and Shift (`Alt-:` as
/// Alt+Shift+`;`). On Linux gpui gives the char the layout makes and no
/// Shift, so any layout's chord is itself.
pub fn us_shifted(c: char) -> char {
    const PAIRS: &str = "1!2@3#4$5%6^7&8*9(0)-_=+[{]}\\|;:'\",<.>/?`~";
    let mut chars = PAIRS.chars();
    while let (Some(plain), Some(shifted)) = (chars.next(), chars.next()) {
        if plain == c {
            return shifted;
        }
    }
    c.to_ascii_uppercase()
}

/// A keystroke as the engine's key: vim mode's (`crate::vim::key_of`), and
/// an Alt chord by the char its key types without Alt.
pub fn key_of(k: &Keystroke) -> Option<Key> {
    if !k.modifiers.alt {
        return crate::vim::key_of(k);
    }
    let mut plain = k.clone();
    plain.modifiers.alt = false;
    // What Alt made of the key (a composed char on some layouts) is not it.
    plain.key_char = None;
    let mut key = crate::vim::key_of(&plain)?;
    if let KeyCode::Char(c) = key.code {
        if plain.modifiers.shift && !key.ctrl {
            key.code = KeyCode::Char(us_shifted(c.to_ascii_lowercase()));
        }
        key.shift = false;
    }
    key.alt = true;
    Some(key)
}

/// Where `key` goes in an editor with Helix mode on: `mode` the view's
/// mode in vim's terms (`HelixView::vim_mode`), `popup` a popup up that
/// Escape closes (its named keys stay its own), `takes` whether the engine
/// has a meaning for the key now (`Helix::takes`), `chords` the Ctrl chords
/// it may take.
pub fn route(key: Option<Key>, mode: Mode, popup: bool, takes: bool, chords: &[char]) -> Route {
    let Some(key) = key else {
        return Route::Keymap;
    };
    let engine = |yes: bool| if yes { Route::Engine } else { Route::Keymap };
    match key.code {
        KeyCode::Char(_) if key.alt => engine(takes),
        // A prompt's line editing has every Ctrl chord (Ctrl+E, Ctrl+K).
        KeyCode::Char(_) if key.ctrl && mode == Mode::CommandLine => Route::Engine,
        KeyCode::Char(c) if key.ctrl => engine(takes && chords.contains(&c)),
        KeyCode::Char(_) if mode == Mode::Insert => Route::TextInput,
        KeyCode::Char(_) => Route::Engine,
        _ if key.ctrl && !key.alt => Route::Keymap,
        _ if popup => Route::Keymap,
        _ => engine(takes),
    }
}

// ---- the tree ---------------------------------------------------------------------

/// The document's tree and symbols as they were before a key, in chars:
/// what the key may ask and no more (`weep_helix::Wants`).
pub struct Tree {
    nodes: Option<weep_syntax::nodes::Nodes>,
    /// The text the tree is of, for bytes and chars both ways.
    rope: weep_text::Rope,
    functions: Vec<Range<usize>>,
    classes: Vec<Range<usize>>,
    comments: Vec<Range<usize>>,
}

/// Which of the engine's objects a symbol is, if any.
pub fn object_kind(kind: SymbolKind) -> Option<ObjectKind> {
    match kind {
        SymbolKind::Function | SymbolKind::Method => Some(ObjectKind::Function),
        SymbolKind::Struct
        | SymbolKind::Class
        | SymbolKind::Enum
        | SymbolKind::Trait
        | SymbolKind::Impl
        | SymbolKind::Type => Some(ObjectKind::Class),
        _ => None,
    }
}

impl Tree {
    /// Of `doc`, what a key wants of it.
    pub fn of(doc: &mut crate::document::Document, wants: Wants) -> Tree {
        let rope = doc.buffer.rope().clone();
        let (nodes, comments) = match doc.syntax() {
            Some(tree) => (
                wants.nodes.then(|| tree.nodes()),
                match wants.comments {
                    true => tree.comments(&rope.to_string()),
                    false => Vec::new(),
                },
            ),
            None => (None, Vec::new()),
        };
        let symbols = match wants.functions || wants.classes {
            true => doc.all_symbols(),
            false => &[],
        };
        Tree::new(rope, nodes, symbols, comments)
    }

    /// From a text, its nodes, symbols and comments (byte ranges).
    pub fn new(
        rope: weep_text::Rope,
        nodes: Option<weep_syntax::nodes::Nodes>,
        symbols: &[Symbol],
        comments: Vec<Range<usize>>,
    ) -> Tree {
        let mut tree = Tree {
            nodes,
            rope,
            functions: Vec::new(),
            classes: Vec::new(),
            comments: Vec::new(),
        };
        for s in symbols {
            let range = tree.chars(s.start..s.end.max(s.start));
            match object_kind(s.kind) {
                Some(ObjectKind::Function) => tree.functions.push(range),
                Some(ObjectKind::Class) => tree.classes.push(range),
                _ => {}
            }
        }
        tree.comments = comments.into_iter().map(|c| tree.chars(c)).collect();
        for list in [&mut tree.functions, &mut tree.classes, &mut tree.comments] {
            list.sort_by_key(|r| (r.start, r.end));
        }
        tree
    }

    fn byte(&self, at: usize) -> usize {
        self.rope.char_to_byte(at.min(self.rope.len_chars()))
    }

    fn bytes(&self, range: Range<usize>) -> Range<usize> {
        self.byte(range.start)..self.byte(range.end)
    }

    fn chars(&self, range: Range<usize>) -> Range<usize> {
        let end = range.end.min(self.rope.len_bytes());
        let start = range.start.min(end);
        self.rope.byte_to_char(start)..self.rope.byte_to_char(end)
    }
}

impl weep_helix::Syntax for Tree {
    fn expand(&self, range: Range<usize>) -> Option<Range<usize>> {
        let found = self.nodes.as_ref()?.expand(self.bytes(range))?;
        Some(self.chars(found))
    }

    fn shrink(&self, range: Range<usize>, at: usize) -> Option<Range<usize>> {
        let found = self
            .nodes
            .as_ref()?
            .shrink(self.bytes(range), self.byte(at))?;
        Some(self.chars(found))
    }

    fn sibling(&self, range: Range<usize>, next: bool) -> Option<Range<usize>> {
        let found = self.nodes.as_ref()?.sibling(self.bytes(range), next)?;
        Some(self.chars(found))
    }

    fn objects(&self, kind: ObjectKind) -> Vec<Range<usize>> {
        match kind {
            ObjectKind::Function => self.functions.clone(),
            ObjectKind::Class => self.classes.clone(),
            ObjectKind::Comment => self.comments.clone(),
            _ => self.read(kind).0,
        }
    }

    fn siblings(&self, range: Range<usize>) -> Vec<Range<usize>> {
        let Some(nodes) = &self.nodes else {
            return Vec::new();
        };
        let found = nodes.siblings(self.bytes(range));
        found.into_iter().map(|r| self.chars(r)).collect()
    }

    fn children(&self, range: Range<usize>) -> Vec<Range<usize>> {
        let Some(nodes) = &self.nodes else {
            return Vec::new();
        };
        let found = nodes.children(self.bytes(range));
        found.into_iter().map(|r| self.chars(r)).collect()
    }

    fn objects_inside(&self, kind: ObjectKind) -> Vec<Range<usize>> {
        self.read(kind).1
    }
}

impl Tree {
    /// The tests, entries or elements the tree itself names, and what is
    /// inside each, in chars; read when a key asks.
    fn read(&self, kind: ObjectKind) -> (Vec<Range<usize>>, Vec<Range<usize>>) {
        let Some(nodes) = &self.nodes else {
            return Default::default();
        };
        let (around, inside) = match kind {
            ObjectKind::Test => nodes.tests(&self.rope.to_string()),
            ObjectKind::Entry => nodes.entries(),
            ObjectKind::Element => nodes.elements(),
            _ => return Default::default(),
        };
        let chars = |list: Vec<Range<usize>>| list.into_iter().map(|r| self.chars(r)).collect();
        (chars(around), chars(inside))
    }
}

// ---- the prompt's completions ----------------------------------------------------

/// What the prompt's Tab completes from: the folders a typed path is read
/// against, and the themes.
pub struct Completions {
    /// Where a relative path starts: the workspace's root, else the
    /// document's folder.
    pub root: PathBuf,
    pub home: Option<PathBuf>,
}

impl Completions {
    /// The folder `dir` names as typed: `~/` the home, an absolute one
    /// itself, else under the root.
    pub fn folder(&self, dir: &str) -> PathBuf {
        if let Some(rest) = dir.strip_prefix("~/") {
            if let Some(home) = &self.home {
                return home.join(rest);
            }
        }
        self.root.join(dir)
    }
}

impl weep_helix::Completions for Completions {
    fn entries(&self, dir: &str) -> Vec<(String, bool)> {
        let Ok(read) = std::fs::read_dir(self.folder(dir)) else {
            return Vec::new();
        };
        read.flatten()
            .filter_map(|e| {
                let name = e.file_name().into_string().ok()?;
                Some((name, e.path().is_dir()))
            })
            .collect()
    }

    fn themes(&self) -> Vec<String> {
        crate::assets::THEMES
            .iter()
            .map(|(name, _)| name.to_string())
            .collect()
    }
}

// ---- the config ------------------------------------------------------------------

/// WEEP's own config file's name in its config folder.
const CONFIG_NAME: &str = "helix.toml";

/// The state's file in WEEP's config folder.
const STATE_FILE: &str = "helix-state";

/// The lines of a load's notification at most, "and N more" one of them.
const SHOWN_LINES: usize = 3;

/// The config Helix mode reads, and whether its `[editor]` options are
/// taken too: `setting` (`weep.helix.configFile`) when given, whether or
/// not it is there yet; else `helix.toml` in WEEP's config folder; else
/// Helix's own `config.toml` in `helix_dir` (its config folder), for its
/// `[keys]` tables alone, whichever `exists` first.
pub fn config_file(
    setting: Option<&str>,
    config: Option<&Path>,
    home: Option<&Path>,
    helix_dir: Option<&Path>,
    exists: impl Fn(&Path) -> bool,
) -> Option<(PathBuf, bool)> {
    if let Some(setting) = setting {
        return expand(setting, home, config).map(|p| (p, true));
    }
    let own = config.map(|c| (c.join(CONFIG_NAME), true));
    let helix = helix_dir.map(|d| (d.join("config.toml"), false));
    [own, helix].into_iter().flatten().find(|(p, _)| exists(p))
}

/// The file `weep/helix/edit-config` opens: the setting's or WEEP's own
/// `helix.toml`, made when missing; never Helix's own file, which WEEP
/// only reads.
pub fn config_file_to_edit(
    setting: Option<&str>,
    config: Option<&Path>,
    home: Option<&Path>,
) -> Option<PathBuf> {
    match setting {
        Some(setting) => expand(setting, home, config),
        None => config.map(|c| c.join(CONFIG_NAME)),
    }
}

/// Helix's own config folder: `$XDG_CONFIG_HOME/helix`, else
/// `~/.config/helix` (`%AppData%\helix` on Windows).
pub fn helix_dir(
    xdg: Option<&Path>,
    appdata: Option<&Path>,
    home: Option<&Path>,
) -> Option<PathBuf> {
    if cfg!(windows) {
        return appdata.map(|a| a.join("helix"));
    }
    xdg.map(|x| x.join("helix"))
        .or_else(|| home.map(|h| h.join(".config").join("helix")))
}

/// What a new `helix.toml` starts with.
pub const CONFIG_TEMPLATE: &str =
    "# WEEP's Helix mode reads this file as Helix reads its config.toml:\n\
# the [keys.normal], [keys.select] and [keys.insert] tables, and the\n\
# [editor] options it has (docs/helix.md lists them).\n\
#\n\
# [keys.normal]\n\
# C-s = \":w\"\n\
# g = { a = \"code_action\" }\n";

/// The notification for a load of `path` that passed over `said`: its
/// title and its text, the first lines and how many more. None with
/// nothing passed over.
pub fn summary(path: &Path, home: Option<&Path>, said: &[String]) -> Option<(String, String)> {
    let n = said.len();
    if n == 0 {
        return None;
    }
    let title = format!("Helix config: {} not used", shown(path, home));
    let first = if n <= SHOWN_LINES { n } else { SHOWN_LINES - 1 };
    let mut lines: Vec<String> = said[..first].to_vec();
    if first < n {
        lines.push(format!("and {} more", n - first));
    }
    Some((title, lines.join("\n")))
}

/// What a load found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Loaded {
    /// Helix mode is off: nothing was read.
    Off,
    /// No config: the default keymaps and options.
    Missing,
    /// `path` was read, that many of its lines passed over.
    Read { path: PathBuf, skipped: usize },
}

#[derive(Default)]
struct ConfigState {
    on: bool,
    /// The file last read (None: none was found) and its time then.
    read: Option<(Option<PathBuf>, Option<SystemTime>)>,
    /// A load's lines waiting for a workspace window to tell them.
    notice: Option<Notice>,
    /// Both modes on was said this run.
    said_both: bool,
    /// `helix-state`'s.
    kept: Kept,
}

impl Global for ConfigState {}

fn setting(cx: &App) -> Option<String> {
    cx.try_global::<AppSettings>()
        .and_then(|s| s.settings.weep_helix_config_file())
}

/// The config for the current settings.
pub fn current_config_file(cx: &App) -> Option<(PathBuf, bool)> {
    let config = weep_settings::weep_config_dir();
    let home = crate::open_path::home();
    let xdg = std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from);
    let appdata = std::env::var_os("APPDATA").map(PathBuf::from);
    let helix = helix_dir(xdg.as_deref(), appdata.as_deref(), home.as_deref());
    config_file(
        setting(cx).as_deref(),
        config.as_deref(),
        home.as_deref(),
        helix.as_deref(),
        Path::is_file,
    )
}

/// The file `weep/helix/edit-config` opens for the current settings.
pub fn config_file_for_edit(cx: &App) -> Option<PathBuf> {
    let config = weep_settings::weep_config_dir();
    let home = crate::open_path::home();
    config_file_to_edit(setting(cx).as_deref(), config.as_deref(), home.as_deref())
}

/// At the start, after the settings: the config and the state when Helix
/// mode is on, and the state's write at the quit.
pub fn init(cx: &mut App) {
    cx.set_global(ConfigState::default());
    tick(cx);
    cx.on_app_quit(|cx| {
        save(cx);
        async {}
    })
    .detach();
}

fn persist_on(cx: &App) -> bool {
    cx.try_global::<AppSettings>()
        .is_some_and(|s| s.settings.weep_helix_persist_state())
}

fn state_file() -> Option<PathBuf> {
    weep_settings::weep_config_dir().map(|d| d.join(STATE_FILE))
}

/// Reads `helix-state` into the engine, once a run; an unreadable file is
/// left alone, and not written over.
fn restore(cx: &mut App) {
    let Some(path) = state_file() else {
        cx.global_mut::<ConfigState>().kept.nowhere();
        return;
    };
    let Some(text) = cx.global_mut::<ConfigState>().kept.read(&path) else {
        return;
    };
    let (taken, now) = with(cx, |helix, _| {
        // An empty file holds nothing to keep.
        let text = text.filter(|t| !t.is_empty());
        (text.is_none_or(|t| helix.restore(&t)), helix.persist())
    });
    cx.global_mut::<ConfigState>().kept.known(&path, taken, now);
}

/// Writes the state if it changed, while Helix mode and `persistState` are
/// on and the file was read this run.
fn save(cx: &mut App) {
    let read = cx
        .try_global::<ConfigState>()
        .is_some_and(|s| s.kept.restored());
    if !read || !persist_on(cx) {
        return;
    }
    let Some(path) = state_file() else {
        return;
    };
    let now = with(cx, |helix, _| helix.persist());
    let state = cx.global_mut::<ConfigState>();
    state.kept.write(&path, now, "Helix mode's");
}

/// The settings' poll, once a second: Helix mode turned on or its config
/// changed reads it again; both modes on is said once a run.
pub fn tick(cx: &mut App) {
    let Some(state) = cx.try_global::<ConfigState>() else {
        return;
    };
    if !enabled(cx) {
        if state.on {
            cx.global_mut::<ConfigState>().on = false;
        }
        return;
    }
    let file = current_config_file(cx).map(|(p, _)| p);
    let now = (file.clone(), file.as_deref().and_then(stamp));
    if !state.on || state.read.as_ref() != Some(&now) {
        load(cx);
    }
    if cx.global::<ConfigState>().kept.unread() && persist_on(cx) {
        restore(cx);
    }
    if cx.global_mut::<ConfigState>().kept.due() {
        save(cx);
    }
    let both = cx
        .try_global::<AppSettings>()
        .is_some_and(|s| s.settings.vim_emulation_enabled());
    let state = cx.global_mut::<ConfigState>();
    if both && !state.said_both && state.notice.is_none() {
        state.said_both = true;
        state.notice = Some(Notice {
            title: "Helix mode".into(),
            text: BOTH_MODES_NOTICE.into(),
        });
    }
    flush_notice(cx);
}

/// Reads the config again over the default keymaps and options. What it
/// found; what it passed over goes on stderr and into the notice.
pub fn load(cx: &mut App) -> Loaded {
    if !enabled(cx) {
        return Loaded::Off;
    }
    let found = current_config_file(cx);
    let file = found.as_ref().map(|(p, _)| p.clone());
    let editor = found.as_ref().is_some_and(|(_, e)| *e);
    let stamp_then = file.as_deref().and_then(stamp);
    let text = file.as_deref().map(std::fs::read_to_string);
    let said = with(cx, |helix, _| match &text {
        Some(Ok(text)) => helix.load_config(text, editor),
        Some(Err(e)) if e.kind() == std::io::ErrorKind::NotFound => {
            helix.reset_config();
            Vec::new()
        }
        Some(Err(e)) => vec![format!("cannot read the file: {e}")],
        None => {
            helix.reset_config();
            Vec::new()
        }
    });
    let state = cx.global_mut::<ConfigState>();
    state.on = true;
    state.read = Some((file.clone(), stamp_then));
    let Some(path) = file.filter(|_| text.as_ref().is_some_and(|t| t.is_ok() || !said.is_empty()))
    else {
        return Loaded::Missing;
    };
    for line in &said {
        eprintln!("weep: {}: {line}", path.display());
    }
    let home = crate::open_path::home();
    if let Some((title, text)) = summary(&path, home.as_deref(), &said) {
        state.notice = Some(Notice { title, text });
    }
    Loaded::Read {
        skipped: said.len(),
        path,
    }
}

/// The notice waiting, taken.
pub fn take_notice(cx: &mut App) -> Option<Notice> {
    cx.default_global::<ConfigState>().notice.take()
}

fn flush_notice(cx: &mut App) {
    if cx.global::<ConfigState>().notice.is_none() {
        return;
    }
    let window = cx
        .active_window()
        .into_iter()
        .chain(cx.windows())
        .find_map(|w| w.downcast::<crate::workspace::Workspace>());
    let Some(window) = window else {
        return;
    };
    let Some(notice) = take_notice(cx) else {
        return;
    };
    let _ = window.update(cx, |this, _, cx| this.helix_notice(notice, cx));
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::Modifiers;

    fn stroke(key: &str, alt: bool, shift: bool, ctrl: bool) -> Keystroke {
        Keystroke {
            modifiers: Modifiers {
                alt,
                shift,
                control: ctrl,
                ..Default::default()
            },
            key: key.into(),
            key_char: None,
        }
    }

    #[test]
    fn an_alt_chord_keeps_alt_and_takes_shift_into_its_char() {
        assert_eq!(
            key_of(&stroke("o", true, false, false)),
            Some(weep_helix::parse_keys("<A-o>")[0])
        );
        assert_eq!(
            key_of(&stroke("c", true, true, false)),
            Some(weep_helix::parse_keys("<A-C>")[0])
        );
        assert_eq!(
            key_of(&stroke(";", true, false, false)),
            Some(weep_helix::parse_keys("<A-;>")[0])
        );
        assert_eq!(
            key_of(&stroke(";", true, true, false)),
            Some(weep_helix::parse_keys("<A-:>")[0])
        );
        assert_eq!(
            key_of(&stroke("9", true, true, false)),
            Some(weep_helix::parse_keys("<A-(>")[0])
        );
        assert_eq!(
            key_of(&stroke("-", true, false, false)),
            Some(weep_helix::parse_keys("<A-minus>")[0])
        );
        assert_eq!(
            key_of(&stroke("-", true, true, false)),
            Some(weep_helix::parse_keys("<A-_>")[0])
        );
        assert_eq!(
            key_of(&stroke(".", true, false, false)),
            Some(weep_helix::parse_keys("<A-.>")[0])
        );
        assert_eq!(
            key_of(&stroke("`", true, false, false)),
            Some(weep_helix::parse_keys("<A-`>")[0])
        );
        assert_eq!(
            key_of(&stroke("backspace", true, false, false)),
            Some(weep_helix::parse_keys("<A-backspace>")[0])
        );
        // On Linux gpui names the char the layout makes, Shift folded into
        // it: a German `(` (Shift+8) and `:` (Shift+.) are themselves.
        for (key, name) in [
            ("(", "<A-(>"),
            (":", "<A-:>"),
            ("_", "<A-_>"),
            ("*", "<A-*>"),
        ] {
            let mut k = stroke(key, true, false, false);
            k.key_char = Some(key.into());
            assert_eq!(key_of(&k), Some(weep_helix::parse_keys(name)[0]));
        }
        // Without Alt it is vim mode's key.
        let w = stroke("w", false, false, true);
        assert_eq!(key_of(&w), crate::vim::key_of(&w));
        assert_eq!(key_of(&w), Some(Key::ctrl('w')));
    }

    #[test]
    fn keys_go_to_the_engine_the_text_input_or_the_keymap() {
        let key = |s: &str| Some(weep_helix::parse_keys(s)[0]);
        let chords = HELIX_CTRL_CHORDS;
        // Plain keys: the engine's, insert mode's the text input's.
        assert_eq!(
            route(key("w"), Mode::Normal, false, true, chords),
            Route::Engine
        );
        assert_eq!(
            route(key("Y"), Mode::Normal, false, false, chords),
            Route::Engine
        );
        assert_eq!(
            route(key("w"), Mode::Insert, false, true, chords),
            Route::TextInput
        );
        assert_eq!(
            route(key("w"), Mode::CommandLine, false, true, chords),
            Route::Engine
        );
        // An Alt chord only where the keymaps bind it.
        assert_eq!(
            route(key("<A-s>"), Mode::Normal, false, true, chords),
            Route::Engine
        );
        assert_eq!(
            route(key("<A-q>"), Mode::Normal, false, false, chords),
            Route::Keymap
        );
        assert_eq!(
            route(key("<A-s>"), Mode::Insert, false, false, chords),
            Route::Keymap
        );
        // A Ctrl chord only when listed, and bound.
        assert_eq!(
            route(key("<C-d>"), Mode::Normal, false, true, chords),
            Route::Engine
        );
        assert_eq!(
            route(key("<C-c>"), Mode::Normal, false, true, chords),
            Route::Keymap
        );
        assert_eq!(
            route(key("<C-s>"), Mode::Normal, false, true, chords),
            Route::Keymap
        );
        assert_eq!(
            route(key("<C-a>"), Mode::Insert, false, false, chords),
            Route::Keymap
        );
        assert_eq!(
            route(key("<C-c>"), Mode::Normal, false, true, &['c']),
            Route::Engine
        );
        assert_eq!(
            route(key("<C-e>"), Mode::CommandLine, false, true, chords),
            Route::Engine
        );
        // Named keys: a popup's first.
        assert_eq!(
            route(key("<esc>"), Mode::Insert, false, true, chords),
            Route::Engine
        );
        assert_eq!(
            route(key("<esc>"), Mode::Insert, true, true, chords),
            Route::Keymap
        );
        assert_eq!(
            route(key("<ret>"), Mode::Insert, true, true, chords),
            Route::Keymap
        );
        assert_eq!(
            route(key("<F5>"), Mode::Normal, false, false, chords),
            Route::Keymap
        );
        assert_eq!(
            route(key("<C-left>"), Mode::Normal, false, true, chords),
            Route::Keymap
        );
        assert_eq!(
            route(None, Mode::Normal, false, true, chords),
            Route::Keymap
        );
    }

    #[test]
    fn the_config_is_the_settings_then_weeps_then_helixs_keys() {
        let config = Path::new("/c/weep");
        let home = Path::new("/home/u");
        let helix = Path::new("/home/u/.config/helix");
        let all = |_: &Path| true;
        let none = |_: &Path| false;
        assert_eq!(
            config_file(
                Some("~/h.toml"),
                Some(config),
                Some(home),
                Some(helix),
                none
            ),
            Some((PathBuf::from("/home/u/h.toml"), true))
        );
        assert_eq!(
            config_file(
                Some("mine.toml"),
                Some(config),
                Some(home),
                Some(helix),
                none
            ),
            Some((PathBuf::from("/c/weep/mine.toml"), true))
        );
        assert_eq!(
            config_file(None, Some(config), Some(home), Some(helix), all),
            Some((PathBuf::from("/c/weep/helix.toml"), true))
        );
        // Helix's own file: its keys alone.
        let only_helix = |p: &Path| p.starts_with("/home/u/.config/helix");
        assert_eq!(
            config_file(None, Some(config), Some(home), Some(helix), only_helix),
            Some((PathBuf::from("/home/u/.config/helix/config.toml"), false))
        );
        assert_eq!(
            config_file(None, Some(config), Some(home), Some(helix), none),
            None
        );
        // Edited: never Helix's own.
        assert_eq!(
            config_file_to_edit(None, Some(config), Some(home)),
            Some(PathBuf::from("/c/weep/helix.toml"))
        );
        assert_eq!(
            config_file_to_edit(Some("~/h.toml"), Some(config), Some(home)),
            Some(PathBuf::from("/home/u/h.toml"))
        );
        if !cfg!(windows) {
            assert_eq!(helix_dir(None, None, Some(home)), Some(helix.to_path_buf()));
            assert_eq!(
                helix_dir(Some(Path::new("/x")), None, Some(home)),
                Some(PathBuf::from("/x/helix"))
            );
        }
    }

    #[test]
    fn a_loads_passed_over_lines_are_summed_up() {
        let path = Path::new("/home/u/h.toml");
        let home = Some(Path::new("/home/u"));
        assert_eq!(summary(path, home, &[]), None);
        let said: Vec<String> = (1..=5).map(|i| format!("line {i}")).collect();
        let (title, text) = summary(path, home, &said).unwrap();
        assert!(
            title.contains("~/h.toml") || title.contains("~\\h.toml"),
            "{title}"
        );
        assert_eq!(text, "line 1\nline 2\nand 3 more");
        // The template is a config that names nothing WEEP lacks.
        let mut helix = Helix::new();
        assert!(helix.load_config(CONFIG_TEMPLATE, true).is_empty());
    }

    #[test]
    fn every_action_the_default_keys_ask_for_is_one_weep_has() {
        use weep_helix::{Context, Effect, HelixView, Mode};
        let fresh = Helix::new();
        let mut asked = Vec::new();
        for mode in [Mode::Normal, Mode::Select, Mode::Insert] {
            for (keys, _) in fresh.bindings(mode) {
                let mut helix = Helix::new();
                let mut view = HelixView::new();
                let mut editor = weep_text::TextEditor::new("fn a() {}\nfn b() {}\n");
                let ctx = Context::default();
                if mode != Mode::Normal {
                    let enter = if mode == Mode::Select { "v" } else { "i" };
                    helix.feed_keys(&mut view, &mut editor, &ctx, &weep_helix::parse_keys(enter));
                }
                let out = helix.feed_keys(&mut view, &mut editor, &ctx, &keys);
                for effect in out.effects {
                    if let Effect::Action(id) = effect {
                        asked.push((weep_helix::keys_text(&keys), id));
                    }
                }
            }
        }
        assert!(asked.len() > 30, "{asked:?}");
        for (keys, id) in &asked {
            assert!(
                crate::keymap::action_for(id).is_some(),
                "{keys} asks for {id}"
            );
        }
        for line in [":fmt", ":theme", ":config-open", ":config-reload"] {
            let mut helix = Helix::new();
            let mut view = HelixView::new();
            let mut editor = weep_text::TextEditor::new("a\n");
            let keys = weep_helix::parse_keys(&format!("{line}<ret>"));
            let out = helix.feed_keys(&mut view, &mut editor, &Context::default(), &keys);
            let [Effect::Action(id)] = &out.effects[..] else {
                panic!("{line}: {:?}", out.effects);
            };
            assert!(
                crate::keymap::action_for(id).is_some(),
                "{line} asks for {id}"
            );
        }
    }

    /// The second pass's tree keys on real trees, each result what `hx`
    /// 25.07.1 (nixpkgs' grammars and queries) left of the same file after
    /// the same keys, recorded 2026-12-24.
    #[test]
    fn the_trees_keys_do_as_the_real_helix_did() {
        use weep_syntax::Language::{Go, Json, Python, Rust, Toml};
        const FNS: &str = "fn a(x: u8, yy: u8, z: u8) {}\nfn b() {}\n";
        const JSON: &str = "{\"a\": 1, \"b\": [1, 2], \"c\": {\"d\": 3}}\n";
        const TOML: &str = "a = 1\n[t]\nb = [1, 2]\nc = \"x\"\n";
        const LIST: &str = "[1, [2, 3], {\"a\": 4}]\n";
        const TESTS: &str = "fn a() {}\n#[test]\nfn t1() { let x = 1; }\nfn b() {}\n";
        const PY: &str =
            "def test_a():\n    pass\n\ndef b():\n    pass\n\ndef test_c():\n    pass\n";
        const GO: &str = "package a\n\nfunc TestA(t *testing.T) {\n\tx()\n}\n\nfunc b() {}\n";
        let cases = [
            (Rust, FNS, "5l<A-o><A-a>d", "fn a(, , ) {}\nfn b() {}\n"),
            (
                Rust,
                FNS,
                "5l<A-o><A-o><A-I>d",
                "fn a(, , ) {}\nfn b() {}\n",
            ),
            (
                Rust,
                FNS,
                "5l<A-a>d",
                "fn a(: , yy: u8, z: u8) {}\nfn b() {}\n",
            ),
            (
                Rust,
                FNS,
                "5l<A-I>d",
                "fn a(: u8, yy: u8, z: u8) {}\nfn b() {}\n",
            ),
            (Rust, FNS, "<A-a>d", "fn  \nfn b() {}\n"),
            (Rust, FNS, "x<A-I>d", "\n\n"),
            (
                Rust,
                FNS,
                "13l<A-a>d",
                "fn a(x: u8, : , z: u8) {}\nfn b() {}\n",
            ),
            (
                Json,
                JSON,
                "2lmied",
                "{: 1, \"b\": [1, 2], \"c\": {\"d\": 3}}\n",
            ),
            (
                Json,
                JSON,
                "2lmaed",
                "{, \"b\": [1, 2], \"c\": {\"d\": 3}}\n",
            ),
            (Json, JSON, "]e]ed", "{\"a\": 1, , \"c\": {\"d\": 3}}\n"),
            (
                Json,
                JSON,
                "14lmied",
                "{\"a\": 1, \"b\": , \"c\": {\"d\": 3}}\n",
            ),
            (
                Json,
                JSON,
                "15lmaed",
                "{\"a\": 1, \"b\": [, 2], \"c\": {\"d\": 3}}\n",
            ),
            (
                Json,
                JSON,
                "28lmaed",
                "{\"a\": 1, \"b\": [1, 2], \"c\": {}}\n",
            ),
            (
                Json,
                JSON,
                "gl[ed",
                "{\"a\": 1, \"b\": [1, 2], \"c\": {}}\n",
            ),
            (Json, JSON, "gl2[ed", "{\"a\": 1, , \"c\": {\"d\": 3}}\n"),
            (Json, JSON, "v]ed", ", \"b\": [1, 2], \"c\": {\"d\": 3}}\n"),
            (Json, LIST, "]e]ed", "[1, , {\"a\": 4}]\n"),
            (Json, LIST, "]e]e]ed", "[1, [2, 3], ]\n"),
            (Toml, TOML, "mied", " = 1\n[t]\nb = [1, 2]\nc = \"x\"\n"),
            (Toml, TOML, "maed", "\n[t]\nb = [1, 2]\nc = \"x\"\n"),
            (Toml, TOML, "]ed", "a = 1\n[t]\n\nc = \"x\"\n"),
            (Toml, TOML, "]e]ed", "a = 1\n[t]\nb = [1, 2]\n\n"),
            (Rust, TESTS, "]Td", "fn a() {}\n#[test]\n\nfn b() {}\n"),
            (Rust, TESTS, "2jwmaTd", "fn a() {}\n#[test]\n\nfn b() {}\n"),
            (
                Python,
                PY,
                "]Td",
                "def test_a():\n    pass\n\ndef b():\n    pass\n\n\n",
            ),
            (
                Python,
                PY,
                "jmaTd",
                "\n\ndef b():\n    pass\n\ndef test_c():\n    pass\n",
            ),
            (Go, GO, "]Td", "package a\n\n\n\nfunc b() {}\n"),
        ];
        let mut failed = Vec::new();
        for (language, text, keys, theirs) in cases {
            let tree = weep_syntax::SyntaxTree::parse(language, text).unwrap();
            let syntax = Tree::new(text.into(), Some(tree.nodes()), &[], Vec::new());
            let ctx = weep_helix::Context {
                syntax: Some(&syntax),
                ..Default::default()
            };
            let mut helix = Helix::new();
            let mut view = weep_helix::HelixView::new();
            let mut editor = weep_text::TextEditor::new(text);
            for key in weep_helix::parse_keys(keys) {
                helix.feed_editor(&mut view, &mut editor, &ctx, key);
            }
            let ours = editor.buffer.text();
            if ours != theirs {
                failed.push(format!("{keys}\n     hx {theirs:?}\n   weep {ours:?}"));
            }
        }
        assert!(failed.is_empty(), "{}", failed.join("\n"));
    }

    #[test]
    fn the_tree_answers_in_chars() {
        let text = "// é\nfn a(x: u8, yy: u8) {}\nstruct S;\n".to_string();
        let tree = weep_syntax::SyntaxTree::parse(weep_syntax::Language::Rust, &text).unwrap();
        let symbols = tree.symbols(&text);
        let comments = tree.comments(&text);
        let t = Tree::new(text.as_str().into(), Some(tree.nodes()), &symbols, comments);
        use weep_helix::Syntax;
        let chars = |s: &str| {
            let at = text.find(s).unwrap();
            let start = text[..at].chars().count();
            start..start + s.chars().count()
        };
        assert_eq!(t.objects(ObjectKind::Comment), vec![chars("// é")]);
        assert_eq!(
            t.objects(ObjectKind::Function),
            vec![chars("fn a(x: u8, yy: u8) {}")]
        );
        assert_eq!(t.objects(ObjectKind::Class), vec![chars("struct S;")]);
        let x = chars("x: u8");
        assert_eq!(t.expand(x.start..x.start + 1), Some(x.clone()));
        assert_eq!(t.sibling(x.clone(), true), Some(chars("yy: u8")));
        assert_eq!(t.sibling(chars("yy: u8"), false), Some(x));
    }

    #[test]
    fn a_long_files_tree_is_read_in_near_linear_time() {
        // 80,000 comments: counting chars from the text's start for each
        // took minutes.
        let text = "// é\nfn a() {}\n".repeat(80_000);
        let comments = (0..80_000).map(|i| i * 16..i * 16 + 5).collect();
        let began = std::time::Instant::now();
        let t = Tree::new(text.as_str().into(), None, &[], comments);
        assert!(began.elapsed().as_secs() < 5, "{:?}", began.elapsed());
        use weep_helix::Syntax;
        let last = 79_999 * 15;
        assert_eq!(
            t.objects(ObjectKind::Comment).last(),
            Some(&(last..last + 4))
        );
    }
}
