//! Toolchains in the workspace (M10): Fleet's `toolchains` key and its
//! `select-toolchain` action, for every kind the language table's rows
//! name (M11, `pack::toolchain_kinds`; Rust's today), each present with a
//! file of a language that names it. Fleet 1.48
//! shows toolchains for Node.js and TypeScript only; the forms probe gives
//! their form (`docs/fleet-probe.md`, "M10: toolchains"), and the Rust row
//! is WEEP's own in that form. M12: the item is the toolchain slot of
//! whichever language's row names a kind; what it and the selector say of
//! a kind (its name, the programs whose path a row shows, the line that
//! installs a missing one) is the kind's own (`weep_toolchain::Kind`).
//!
//! - **The choice**: the workspace's own settings file's `toolchains`
//!   entry for the kind, else the user's (`weep_settings::toolchains`). It
//!   is read when the workspace opens and applied at once
//!   (`weep_toolchain::activate`), before any file opens and so before any
//!   server or run starts: from then on every process of the kind's tools
//!   under the root starts with the chosen toolchain. Nothing chosen
//!   changes nothing. Fleet writes nothing on a choice (it keeps the
//!   binding in its workspace store); WEEP has no such store, so the entry
//!   is WEEP's, in the file Fleet's own "Edit in settings.json" opens for
//!   the key. A chosen toolchain this machine lacks is said in a
//!   notification.
//! - **Quiet until needed** (rule 4): the status bar item and the
//!   discovery behind it wait for a file of the kind in the workspace's
//!   file index. Discovery reads files only; the versions that need the
//!   toolchains run (`Kind::probe`) are asked for when Smart Mode is on (the
//!   server runs them anyway) or when the selector opens.
//! - **The status item** (Fleet's form): at the status bar's right end, the
//!   kind's name and the version ("Rust 1.95.0"), the tooltip "Select Rust
//!   Toolchain..." (Fleet: "Select Node.js Interpreter..."); a click opens
//!   the selector.
//! - **The selector** (`toolchain_popup.rs`, Fleet's "Toolchains"): the add
//!   row "Add Rust Toolchain..." (a folder asked in WEEP's prompt; Fleet
//!   opens its file chooser) with "Edit in settings.json" (the workspace's
//!   file opened with `"toolchains": []` in it, the caret in the brackets),
//!   then the toolchains of the current context's kind, the one in use
//!   checked. A choice is written (the detected one takes the entry out
//!   again, so the workspace follows rustup's own rules; not the JDK's,
//!   whose detected JDK runs only once chosen, `detected_runs_unchosen`),
//!   applied, and the language servers restart.
//!
//! The web pack (`docs/web/package.md`) brought the second kind, Node.js,
//! and with it three things a kind now says of itself: its **noun** (the
//! item's tooltip and the add row read "Select Node.js Interpreter..."
//! and "Add Node.js Interpreter...", Fleet's own words, where Rust's read
//! "Toolchain"); its **list key** (Fleet's `nodejs.interpreters`: each
//! entry is a toolchain of the kind by its path, beside the ones found,
//! and the selector's "Edit in settings.json" opens the user's file at
//! that key, as Fleet's does for Node.js); and whether it **follows the
//! pin** (a bare `node` reads no `.nvmrc`, so where the user chose
//! nothing the detected toolchain is applied, once a file of the kind is
//! in the workspace).
//!
//! The Python pack (`docs/python.md`, "Environments and paths") brought
//! four more, each the kind's own data and no language's name here: the
//! **programs a kind's discovery asks** (Fleet's `poetry.executable`,
//! `pipenv.executable`, `conda.executable`), read from the user's own
//! settings and handed to `weep_toolchain::set_programs`, a change finding
//! the toolchains again; the **terminal key**
//! (`python.terminal.activateVirtualEnv`): a new terminal gets the
//! applied toolchain's variables and folders where it is an environment
//! ([`Workspace::toolchain_terminal_env`]); the **run paths key**
//! (`python.extraPaths`), handed to `weep_toolchain::set_run_paths` for
//! the runs a library starts by itself; and **discovery again**: the
//! selector finds the toolchains again each time it opens, and a run,
//! test or debug session whose applied toolchain went from the disk finds
//! them again first and says what it uses now
//! ([`Workspace::toolchains_before_start`]). A row's tag (`Poetry`,
//! `conda: base`) follows its version in the selector.
//!
//! The Java and Kotlin pack's JDK (`weep_toolchain::jdk`) needs nothing
//! new here: its item is "Java 21.0.5" and "Select Java JDK...", its rows
//! tagged with the vendor, its list key Fleet's `java.runtimes` and its
//! terminal key Fleet's `java.terminal.addJavaToolchain`; a choice restarts
//! JDT LS, which is told the JDK in its settings
//! (`weep_lsp::servers::toolchain_settings`).

use super::*;
use crate::toolchain_popup::{ToolchainItem, ToolchainPopup, ToolchainPopupEvent};
use gpui::AnyElement;
use weep_settings::toolchains as setting;
use weep_toolchain::{Discovery, Kind};

/// One kind's state in the workspace.
pub(super) struct KindState {
    kind: &'static Kind,
    /// A file of the kind is in the workspace.
    present: bool,
    /// What discovery found (with versions once probed).
    discovery: Option<Discovery>,
    probed: bool,
    probing: bool,
    /// The chosen key (the workspace's entry, else the user's).
    chosen: Option<String>,
    /// The chosen key came from the workspace's own file.
    chosen_here: bool,
    /// The missing choice was said once.
    reported: Option<String>,
    /// Counts the discoveries, so a probe of an older one is not taken.
    generation: u64,
    /// A toolchain found gone at a start was said once.
    gone_reported: Option<String>,
}

/// The workspace's toolchains and the open selector.
pub(super) struct ToolchainsState {
    kinds: Vec<KindState>,
    popup: Option<(Entity<ToolchainPopup>, &'static str)>,
}

impl Default for ToolchainsState {
    fn default() -> Self {
        ToolchainsState {
            // M11: the kinds the language table's rows name.
            kinds: crate::pack::toolchain_kinds()
                .into_iter()
                .map(|kind| KindState {
                    kind,
                    present: false,
                    discovery: None,
                    probed: false,
                    probing: false,
                    chosen: None,
                    chosen_here: false,
                    reported: None,
                    generation: 0,
                    gone_reported: None,
                })
                .collect(),
            popup: None,
        }
    }
}

/// What the status bar says about the toolchain.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::workspace) struct ToolchainStatus {
    pub text: SharedString,
    pub tooltip: SharedString,
}

/// A toolchain's name in Fleet's form: the kind's name and the version
/// ("Node.js 24.22.3"); the name alone before the version is known.
fn display_name(kind: &Kind, version: Option<&str>) -> String {
    match version {
        Some(v) => format!("{} {v}", kind.name),
        None => kind.name.to_string(),
    }
}

/// The status item's words for a kind's discovery and choice.
pub(in crate::workspace) fn status_words(
    kind: &Kind,
    found: &Discovery,
    chosen: Option<&str>,
) -> ToolchainStatus {
    // Fleet's pattern: "Select Node.js Interpreter...".
    let mut tooltip = format!("Select {} {}...", kind.name, kind.noun);
    // A pin nothing installed meets while one with a version runs (Go's
    // `go 1.99` under `GOTOOLCHAIN=local`): said where the pointer rests.
    if let (Some(missing), Some(t)) = (&found.missing, found.effective(chosen)) {
        if t.version.is_some() && !found.chosen_missing(chosen) {
            let from = found.reason.as_deref().unwrap_or("the workspace");
            tooltip = format!("{tooltip} ({from} asks for {missing}, which is not installed)");
        }
    }
    let tooltip: SharedString = tooltip.into();
    let text = if found.chosen_missing(chosen) {
        format!("{}: not found", kind.name)
    } else {
        match (found.effective(chosen), &found.missing) {
            // The .NET SDK's kind: the workspace's `global.json` asks for an
            // SDK the install lacks, so the host resolves none.
            (Some(t), Some(missing)) if t.version.is_none() => {
                format!("{} {missing}: not installed", kind.name)
            }
            (Some(t), _) => display_name(kind, t.version.as_deref()),
            (None, _) => format!("No {} {}", kind.name, noun_in_text(kind)),
        }
    };
    ToolchainStatus {
        text: text.into(),
        tooltip,
    }
}

/// A kind's noun inside a sentence: lower case, but for an acronym (the
/// .NET SDK's "SDK").
fn noun_in_text(kind: &Kind) -> String {
    if kind.noun.chars().any(char::is_lowercase) {
        kind.noun.to_lowercase()
    } else {
        kind.noun.to_string()
    }
}

/// The selector's rows for a discovery: each toolchain in Fleet's form
/// (name and version, its program's path, the one in use checked), then a
/// pinned one nobody installed (WEEP's own row).
pub(in crate::workspace) fn popup_items(
    kind: &Kind,
    found: &Discovery,
    chosen: Option<&str>,
) -> Vec<ToolchainItem> {
    let current = found.effective(chosen).map(|t| t.key.clone());
    let mut items: Vec<ToolchainItem> = found
        .toolchains
        .iter()
        .map(|t| {
            // The first of the kind's programs the toolchain has.
            let program = kind.programs.iter().find_map(|p| t.tool(p));
            let path = match (program, &t.home) {
                (Some(p), _) => weep_toolchain::tilde(p),
                (None, Some(home)) => weep_toolchain::tilde(home),
                (None, None) => t.name.clone(),
            };
            // What tells it apart, where the kind gives it (`Poetry`).
            let name = display_name(kind, t.version.as_deref());
            ToolchainItem {
                key: t.key.clone(),
                name: match &t.tag {
                    Some(tag) => format!("{name} ({tag})"),
                    None => name,
                },
                path,
                current: current.as_deref() == Some(t.key.as_str()),
                missing: false,
            }
        })
        .collect();
    if let Some(m) = &found.missing {
        let from = found.reason.as_deref().unwrap_or("the workspace");
        items.push(ToolchainItem {
            key: m.clone(),
            name: format!("{} {m}", kind.name),
            path: format!("not installed ({from})"),
            current: false,
            missing: true,
        });
    }
    items
}

/// What is said when the toolchain applied went from the disk: which one,
/// and the one found now (with why, where nothing is chosen), or how to
/// choose one.
pub(in crate::workspace) fn gone_words(
    kind: &Kind,
    gone: &weep_toolchain::Toolchain,
    now: Option<&weep_toolchain::Toolchain>,
    reason: Option<&str>,
) -> String {
    let what = |t: &weep_toolchain::Toolchain| {
        let program = kind.programs.iter().find_map(|p| t.tool(p));
        match (program, &t.home) {
            (Some(p), _) => weep_toolchain::tilde(p),
            (None, Some(home)) => weep_toolchain::tilde(home),
            (None, None) => t.name.clone(),
        }
    };
    let head = format!(
        "{} is gone (deleted, or a link to one that was)",
        what(gone)
    );
    match now {
        Some(t) if t.key != gone.key => {
            let label = match (&t.version, &t.tag) {
                (Some(v), Some(tag)) => format!("{} {v} ({tag}), ", kind.name),
                (Some(v), None) => format!("{} {v}, ", kind.name),
                (None, Some(tag)) => format!("{} ({tag}), ", kind.name),
                (None, None) => String::new(),
            };
            let why = reason.map(|r| format!(" ({r})")).unwrap_or_default();
            format!("{head}; found again: {label}{}{why}", what(t))
        }
        _ => format!(
            "{head}, and none is used in its place. Choose one: Select {} {}...",
            kind.name, kind.noun
        ),
    }
}

/// What is said of a toolchain the workspace names and the machine lacks:
/// WEEP installs none, and the kind's line that does.
pub(in crate::workspace) fn missing_words(install: Option<&str>) -> String {
    match install {
        Some(line) => format!("WEEP installs no toolchain. To install it: {line}"),
        None => "WEEP installs no toolchain.".into(),
    }
}

/// What is said of a folder that holds no toolchain of `kind`: the
/// programs looked for there.
pub(in crate::workspace) fn no_toolchain_words(kind: &Kind, folder: &Path) -> String {
    let programs: Vec<String> = kind.programs.iter().map(|p| format!("bin/{p}")).collect();
    format!("{} holds no {}", folder.display(), programs.join(" or "))
}

/// The paths an entry list of a kind's own key holds (Fleet's
/// `nodejs.interpreters`). Fleet's data gives the key and "Node.js
/// interpreters", not the entries' shape, so this is an estimate: each
/// entry a path as a string, or an object with a `path`.
pub(in crate::workspace) fn listed_paths(value: Option<&serde_json::Value>) -> Vec<PathBuf> {
    // Fleet's `dotnet.dotnetCli` says "One or more": a lone path too.
    let one = value.filter(|v| v.is_string()).cloned().map(|v| vec![v]);
    value
        .and_then(serde_json::Value::as_array)
        .cloned()
        .or(one)
        .into_iter()
        .flatten()
        .filter_map(|entry| match &entry {
            serde_json::Value::String(path) => Some(path.trim().to_string()),
            other => other
                .get("path")
                .and_then(serde_json::Value::as_str)
                .map(|p| p.trim().to_string()),
        })
        .filter(|path| !path.is_empty())
        .map(PathBuf::from)
        .collect()
}

/// What to put into a settings file's text so that it holds `key` with an
/// empty list, when it does not yet: the char offset, the text to insert
/// there, and where the caret then goes (inside the brackets). `None`
/// when the text has the key (the caret then goes to it,
/// `weep_settings::workspace::key_offset`) or is no object to add to.
pub(in crate::workspace) fn list_key_insert(
    text: &str,
    key: &str,
) -> Option<(usize, String, usize)> {
    if text.contains(&format!("\"{key}\"")) {
        return None;
    }
    let brace = text.find('{')?;
    let at = text[..brace].chars().count() + 1;
    // The first member, or the only one.
    let alone = text[brace + 1..].trim_start().starts_with('}');
    let head = format!("\n  \"{key}\": [");
    let caret = at + head.chars().count();
    Some((
        at,
        format!("{head}]{}", if alone { "" } else { "," }),
        caret,
    ))
}

/// The toolchain applied for a kind: the chosen one where it is here;
/// with nothing chosen, the detected one for a kind whose programs do not
/// read the workspace's pin themselves, once a file of the kind is in the
/// workspace; else none (the processes run what they would without WEEP).
pub(in crate::workspace) fn applied(
    kind: &Kind,
    found: Option<&Discovery>,
    chosen: Option<&str>,
    present: bool,
) -> Option<weep_toolchain::Toolchain> {
    match chosen {
        Some(key) => found?.find(key).cloned(),
        None if kind.follows_pin && present => found?.effective(None).cloned(),
        None => None,
    }
}

/// The workspace entry a choice of `key` writes: none when, without one,
/// the workspace would use `key` anyway (the user's choice, else the
/// detected toolchain).
pub(in crate::workspace) fn entry_for(
    key: &str,
    user: Option<&str>,
    detected: Option<&str>,
) -> Option<String> {
    let without = user.or(detected);
    (without != Some(key)).then(|| key.to_string())
}

/// Whether the kind's detected toolchain is what its processes run with
/// nothing chosen, so that choosing it needs no entry: a kind that follows
/// the pin applies it; Rust's `cargo` (rustup's rules) and the .NET host
/// (the install on `PATH`) pick it themselves. Not the JDK's: its detected
/// JDK may be a pin's, which a bare `java` does not read, and with nothing
/// chosen none is applied (`docs/java.md` point 10), so a JDK picked in the
/// selector is always written and applied.
pub(in crate::workspace) fn detected_runs_unchosen(kind: &Kind) -> bool {
    kind.follows_pin || kind.id != weep_toolchain::jdk::ID
}

/// A folder as typed into the prompt: `~` for the home folder, relative to
/// the workspace otherwise.
fn typed_folder(text: &str, root: &Path) -> PathBuf {
    let text = text.trim();
    let path = match text.strip_prefix('~') {
        Some(rest) => match weep_toolchain::home() {
            Some(home) => home.join(rest.trim_start_matches(['/', '\\'])),
            None => PathBuf::from(text),
        },
        None => PathBuf::from(text),
    };
    if path.is_absolute() {
        path
    } else {
        root.join(path)
    }
}

impl Workspace {
    /// When the workspace opens: the choices read and applied, the
    /// settings followed.
    pub(super) fn init_toolchains(&mut self, cx: &mut Context<Self>) {
        self.follow_kind_settings(cx);
        for ix in 0..self.toolchains.kinds.len() {
            self.read_toolchain_choice(ix, cx);
        }
        cx.observe_global::<AppSettings>(|this, cx| {
            this.follow_kind_settings(cx);
            for ix in 0..this.toolchains.kinds.len() {
                let before = this.toolchains.kinds[ix].chosen.clone();
                this.read_toolchain_choice(ix, cx);
                if this.toolchains.kinds[ix].chosen != before {
                    this.restart_servers(cx);
                }
            }
        })
        .detach();
    }

    /// What the kinds read of the settings beside the choice: the programs
    /// their discovery asks (the user's own settings alone: a cloned
    /// repository names no program WEEP runs), a change of which finds
    /// the toolchains again; and the folders their runs import from (the
    /// workspace's settings).
    fn follow_kind_settings(&mut self, cx: &mut Context<Self>) {
        let user = Self::settings(cx);
        let mut programs: Vec<(String, PathBuf)> = Vec::new();
        for state in &self.toolchains.kinds {
            for (key, name) in state.kind.program_keys {
                if let Some(path) = user.str(key).map(str::trim).filter(|p| !p.is_empty()) {
                    programs.push((name.to_string(), PathBuf::from(path)));
                }
            }
        }
        let here = settings::for_root(cx, &self.root);
        // Fleet's `maven.home` and `maven.user.settings` for the lines a
        // `maven` or `maven-run` row resolves to (the build tool's tree
        // reads the same keys for its own rows).
        weep_run::jvm::program::set_maven(
            &self.root,
            weep_run::jvm::program::MavenSettings::read(&|key| here.get(key).cloned()),
        );
        for state in &self.toolchains.kinds {
            if let Some(key) = state.kind.run_paths_key {
                let listed: Vec<String> = listed_paths(here.get(key))
                    .iter()
                    .map(|p| p.to_string_lossy().into_owned())
                    .collect();
                let dirs = super::runs::extra_python_paths(&self.root, &listed);
                weep_toolchain::set_run_paths(&self.root, state.kind.id, dirs);
            }
        }
        if weep_toolchain::set_programs(programs) {
            for ix in 0..self.toolchains.kinds.len() {
                if self.toolchains.kinds[ix].discovery.is_some() {
                    self.refresh_toolchains(ix, cx);
                }
            }
        }
    }

    /// Finds a kind's toolchains again (files alone; the versions known
    /// kept), applies what that says, restarts the servers when the
    /// toolchain applied changed, and probes again where the first
    /// discovery was probed or the selector shows the kind.
    fn refresh_toolchains(&mut self, ix: usize, cx: &mut Context<Self>) {
        let state = &self.toolchains.kinds[ix];
        let (kind, chosen) = (state.kind, state.chosen.clone());
        let before = applied(
            kind,
            state.discovery.as_ref(),
            chosen.as_deref(),
            state.present,
        )
        .map(|t| t.key);
        let was_probed = state.probed;
        let mut found = self.discover_toolchains(kind, chosen.as_deref(), cx);
        if let Some(old) = &self.toolchains.kinds[ix].discovery {
            for t in &mut found.toolchains {
                let same = old.find(&t.key).filter(|o| o.home == t.home);
                if let Some(o) = same.filter(|_| t.version.is_none()) {
                    t.version = o.version.clone();
                }
            }
        }
        let state = &mut self.toolchains.kinds[ix];
        state.discovery = Some(found);
        state.generation += 1;
        state.probed = false;
        state.probing = false;
        self.apply_toolchain(ix);
        let state = &self.toolchains.kinds[ix];
        let after = applied(
            kind,
            state.discovery.as_ref(),
            chosen.as_deref(),
            state.present,
        )
        .map(|t| t.key);
        if before != after {
            self.restart_servers(cx);
        }
        let shown = self
            .toolchains
            .popup
            .as_ref()
            .is_some_and(|(_, id)| *id == kind.id);
        if was_probed || shown {
            self.probe_toolchains(ix, cx);
        }
        self.refresh_toolchain_popup(cx);
        cx.notify();
    }

    /// Before a run, a test run or a debug session starts: a kind whose
    /// applied toolchain went from the disk (a `.venv` deleted or made
    /// anew, the interpreter it linked to collected) finds its toolchains
    /// again, once, and says what the start uses now, so it does not fail
    /// with "No such file or directory".
    pub(super) fn toolchains_before_start(&mut self, cx: &mut Context<Self>) {
        for ix in 0..self.toolchains.kinds.len() {
            let state = &self.toolchains.kinds[ix];
            if !state.present {
                continue;
            }
            let kind = state.kind;
            let Some(gone) = weep_toolchain::active_of(kind.id, &self.root)
                .filter(|t| !weep_toolchain::still_there(t))
            else {
                continue;
            };
            self.refresh_toolchains(ix, cx);
            let state = &mut self.toolchains.kinds[ix];
            if state.gone_reported.as_deref() == Some(gone.key.as_str()) {
                continue;
            }
            state.gone_reported = Some(gone.key.clone());
            let now = weep_toolchain::active_of(kind.id, &self.root);
            let reason = state
                .discovery
                .as_ref()
                .and_then(|d| d.reason.clone())
                .filter(|_| state.chosen.is_none());
            let words = gone_words(kind, &gone, now.as_ref(), reason.as_deref());
            let noun = noun_in_text(kind);
            // Its point is the paths at its end: shown whole, not cut at
            // a card's three lines.
            let title = format!("The {} {noun} is gone", kind.name);
            self.notifications.update(cx, |n, cx| {
                let id = n.push(Level::Warning, title, Some(words), cx);
                n.show_whole(id);
            });
        }
    }

    /// A new terminal's variables from the toolchains applied in the
    /// workspace, for the kinds whose terminal key is on (on unless the
    /// workspace's settings turn it off): an environment's variables and
    /// its folders first on `PATH`.
    pub(super) fn toolchain_terminal_env(&self, cx: &App) -> Vec<(String, String)> {
        let here = settings::for_root(cx, &self.root);
        weep_toolchain::terminal_env(
            &weep_toolchain::active(&self.root),
            |key| here.bool(key).unwrap_or(true),
            std::env::var_os("PATH"),
        )
    }

    /// A kind's toolchains for this workspace: what its discovery finds
    /// (with a chosen folder), and the entries of its own list key in the
    /// settings (Fleet's `nodejs.interpreters`), each a toolchain by its
    /// path where one is there.
    fn discover_toolchains(
        &self,
        kind: &'static Kind,
        chosen: Option<&str>,
        cx: &App,
    ) -> Discovery {
        let mut found = kind.discover_with(&self.root, chosen);
        let Some(key) = kind.list_key else {
            return found;
        };
        let settings = settings::for_root(cx, &self.root);
        for path in listed_paths(settings.get(key)) {
            let path = typed_folder(&path.to_string_lossy(), &self.root);
            if let Some(mut toolchain) = (kind.from_folder)(&path) {
                if found.find(&toolchain.key).is_none() {
                    toolchain.source = key.to_string();
                    found.toolchains.push(toolchain);
                }
            }
        }
        found
    }

    /// Applies what [`applied`] says for the kind.
    fn apply_toolchain(&mut self, ix: usize) {
        let state = &self.toolchains.kinds[ix];
        let toolchain = applied(
            state.kind,
            state.discovery.as_ref(),
            state.chosen.as_deref(),
            state.present,
        );
        weep_toolchain::activate(&self.root, state.kind.id, toolchain);
    }

    /// Reads the kind's choice and applies it.
    fn read_toolchain_choice(&mut self, ix: usize, cx: &mut Context<Self>) {
        let kind = self.toolchains.kinds[ix].kind;
        let here = match setting::read_workspace(&self.root) {
            Ok(entries) => entries,
            Err(e) => {
                self.notify_error("Cannot read the workspace settings", format!("{e:#}"), cx);
                Vec::new()
            }
        };
        let user = Self::settings(cx).toolchains();
        let chosen = setting::chosen(&here, &user, kind.id);
        let state = &mut self.toolchains.kinds[ix];
        state.chosen_here = setting::key_of(&here, kind.id).is_some();
        if state.chosen == chosen && (chosen.is_none() || state.discovery.is_some()) {
            return;
        }
        state.chosen = chosen.clone();
        let Some(key) = chosen else {
            self.apply_toolchain(ix);
            return;
        };
        // Files only: fast enough to apply before the first server starts.
        let found = match state.discovery.take() {
            Some(d) if d.find(&key).is_some() => d,
            _ => self.discover_toolchains(kind, Some(&key), cx),
        };
        let toolchain = found.find(&key).cloned();
        let state = &mut self.toolchains.kinds[ix];
        state.discovery = Some(found);
        weep_toolchain::activate(&self.root, kind.id, toolchain.clone());
        if toolchain.is_none() && state.reported.as_deref() != Some(key.as_str()) {
            state.reported = Some(key.clone());
            self.notify_error(
                "Toolchain not found",
                format!(
                    "The {} toolchain \"{key}\" in the settings' \"toolchains\" is not on this machine; the detected one is used",
                    kind.name
                ),
                cx,
            );
        }
    }

    /// The file index was rebuilt: which kinds are present now.
    pub(super) fn toolchains_indexed(&mut self, cx: &mut Context<Self>) {
        let index = self.file_index.clone();
        let smart = self.smart.enabled;
        for ix in 0..self.toolchains.kinds.len() {
            let state = &mut self.toolchains.kinds[ix];
            let present = index
                .entries()
                .iter()
                .any(|e| crate::pack::kind_owns(state.kind, e));
            if present == state.present {
                continue;
            }
            state.present = present;
            if present {
                if state.discovery.is_none() {
                    let (kind, chosen) = (state.kind, state.chosen.clone());
                    let found = self.discover_toolchains(kind, chosen.as_deref(), cx);
                    self.toolchains.kinds[ix].discovery = Some(found);
                }
                if smart {
                    self.probe_toolchains(ix, cx);
                }
            }
            // A kind that follows the workspace's pin: the detected
            // toolchain from now on, and none again once its files go.
            self.apply_toolchain(ix);
            cx.notify();
        }
    }

    /// Runs the kind's probe on the background executor; the versions land
    /// in the status item and an open selector.
    fn probe_toolchains(&mut self, ix: usize, cx: &mut Context<Self>) {
        let state = &mut self.toolchains.kinds[ix];
        if state.probed || state.probing {
            return;
        }
        let Some(mut found) = state.discovery.clone() else {
            return;
        };
        state.probing = true;
        let kind = state.kind;
        let generation = state.generation;
        let root = self.root.clone();
        cx.spawn(async move |this, cx| {
            let found = cx
                .background_spawn(async move {
                    (kind.probe)(&root, &mut found);
                    found
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                let state = &mut this.toolchains.kinds[ix];
                // Found again meanwhile: that discovery is probed instead.
                if state.generation != generation {
                    return;
                }
                state.probing = false;
                state.probed = true;
                // A toolchain added meanwhile stays.
                let mut found = found;
                if let Some(old) = &state.discovery {
                    for t in &old.toolchains {
                        if found.find(&t.key).is_none() {
                            found.toolchains.push(t.clone());
                        }
                    }
                }
                // The toolchain applied is now the one with a version;
                // the detected one may be another now its version is
                // known (a pin the `PATH`'s satisfies after all).
                let before = applied(
                    kind,
                    state.discovery.as_ref(),
                    state.chosen.as_deref(),
                    state.present,
                )
                .map(|t| t.key);
                state.discovery = Some(found);
                this.apply_toolchain(ix);
                let state = &this.toolchains.kinds[ix];
                let after = applied(
                    kind,
                    state.discovery.as_ref(),
                    state.chosen.as_deref(),
                    state.present,
                )
                .map(|t| t.key);
                if before != after {
                    this.restart_servers(cx);
                }
                this.refresh_toolchain_popup(cx);
                cx.notify();
            });
        })
        .detach();
    }

    /// The kind the current context means: the active file's when it has
    /// one present, else the first present.
    fn toolchain_context(&self, cx: &App) -> Option<usize> {
        let active = self.active_editor().and_then(|e| e.read(cx).path(cx));
        let kinds = &self.toolchains.kinds;
        active
            .and_then(|p| {
                kinds
                    .iter()
                    .position(|k| k.present && crate::pack::kind_owns(k.kind, &p.to_string_lossy()))
            })
            .or_else(|| kinds.iter().position(|k| k.present))
    }

    /// M10: the Settings tool's Toolchains rows: each kind with a file in
    /// the workspace, and its toolchain's name in the status item's words.
    pub(crate) fn toolchain_rows(&self, _cx: &App) -> Vec<crate::settings_view::ToolchainRow> {
        self.toolchains
            .kinds
            .iter()
            .filter(|k| k.present)
            .map(|k| crate::settings_view::ToolchainRow {
                kind: k.kind.id,
                label: match &k.discovery {
                    Some(found) => status_words(k.kind, found, k.chosen.as_deref()).text,
                    None => k.kind.name.into(),
                },
            })
            .collect()
    }

    /// M10: "Edit in settings.json" in the Settings tool's workspace scope:
    /// the workspace's `.weep/settings.json` with `key` in it (a list, as
    /// each such key is), the caret in its value; `toolchains` as the
    /// selector's link does it.
    pub(super) fn edit_workspace_settings(
        &mut self,
        key: Option<&'static str>,
        cx: &mut Context<Self>,
    ) {
        if key == Some(setting::KEY) {
            self.edit_toolchains_setting(cx);
            return;
        }
        // A list key starts as `[]`; a pack's list or map as its default.
        let empty = key.map(|k| {
            let value = crate::pack_shown::default_of(k)
                .unwrap_or_else(|| serde_json::Value::Array(Vec::new()));
            (k, value)
        });
        match weep_settings::workspace::prepare_edit(&self.root, empty) {
            Ok((path, at)) => {
                self.open_path(path, false, cx);
                if let (Some(at), Some(editor)) = (at, self.active_editor().cloned()) {
                    editor.update(cx, |e, cx| e.select_range(at..at, cx));
                }
                self.focus_active_editor(cx);
            }
            Err(e) => self.notify_error("Cannot open the workspace settings", format!("{e:#}"), cx),
        }
    }

    /// The status bar's toolchain item, while a file of a kind is in the
    /// workspace.
    pub(in crate::workspace) fn toolchain_status(&self, cx: &App) -> Option<ToolchainStatus> {
        let state = &self.toolchains.kinds[self.toolchain_context(cx)?];
        let found = state.discovery.as_ref()?;
        Some(status_words(state.kind, found, state.chosen.as_deref()))
    }

    /// A click on the status item: the selector.
    pub(in crate::workspace) fn toolchain_status_clicked(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.select_toolchain(&SelectToolchain, window, cx);
    }

    /// `select-toolchain`: Fleet's "Toolchains" selector for the current
    /// context's kind.
    fn select_toolchain(&mut self, _: &SelectToolchain, _: &mut Window, cx: &mut Context<Self>) {
        let Some(ix) = self.toolchain_context(cx) else {
            self.notify(
                Level::Info,
                "No toolchains",
                Some("No file in this workspace is of a language with toolchains".into()),
                cx,
            );
            return;
        };
        self.open_toolchain_selector(ix, cx);
    }

    /// Fleet's `choose-jdk`: the selector for the JDK kind, whatever file
    /// is active, while a file of one of its languages is here.
    fn choose_jdk(&mut self, _: &ChooseJdk, _: &mut Window, cx: &mut Context<Self>) {
        let jdk = weep_toolchain::jdk::KIND.id;
        let kinds = &self.toolchains.kinds;
        match kinds.iter().position(|k| k.present && k.kind.id == jdk) {
            Some(ix) => self.open_toolchain_selector(ix, cx),
            None => self.notify(
                Level::Info,
                "No JDK to select",
                Some("No Java or Kotlin file is in this workspace".into()),
                cx,
            ),
        }
    }

    /// The "Toolchains" selector for the kind at `ix`.
    fn open_toolchain_selector(&mut self, ix: usize, cx: &mut Context<Self>) {
        // Found again each time it opens (files alone, the versions known
        // kept): an environment made or deleted since shows as it is.
        self.refresh_toolchains(ix, cx);
        let state = &self.toolchains.kinds[ix];
        let kind = state.kind;
        let found = state.discovery.clone().unwrap_or_default();
        let items = popup_items(kind, &found, state.chosen.as_deref());
        let add = format!("Add {} {}...", kind.name, kind.noun);
        let popup = cx.new(|cx| ToolchainPopup::new(add, items, cx));
        cx.subscribe(&popup, |this, popup, event: &ToolchainPopupEvent, cx| {
            if this.toolchains.popup.as_ref().map(|(p, _)| p) != Some(&popup) {
                return;
            }
            let (_, kind) = this.toolchains.popup.take().expect("checked");
            match event {
                ToolchainPopupEvent::Choose(key) => this.choose_toolchain(kind, key, cx),
                ToolchainPopupEvent::Missing(channel) => {
                    let line = weep_toolchain::kind(kind).map(|k| (k.install)(channel));
                    this.notify(
                        Level::Info,
                        format!("{channel} is not installed"),
                        Some(missing_words(line.as_deref())),
                        cx,
                    );
                }
                ToolchainPopupEvent::Add => {
                    this.ask_toolchain_folder(kind, cx);
                    cx.notify();
                    return;
                }
                ToolchainPopupEvent::EditSettings => {
                    match weep_toolchain::kind(kind).and_then(|k| k.list_key) {
                        Some(key) => this.edit_toolchain_list(key, cx),
                        None => this.edit_toolchains_setting(cx),
                    }
                    cx.notify();
                    return;
                }
                ToolchainPopupEvent::Cancel => {}
            }
            this.focus_active_editor(cx);
            cx.notify();
        })
        .detach();
        let handle = popup.read(cx).focus_handle(cx);
        self.toolchains.popup = Some((popup, kind.id));
        self.focus_later(handle, cx);
        self.probe_toolchains(ix, cx);
        cx.notify();
    }

    /// The open selector's rows again, after a probe.
    fn refresh_toolchain_popup(&mut self, cx: &mut Context<Self>) {
        let Some((popup, kind_id)) = self.toolchains.popup.clone() else {
            return;
        };
        let Some(state) = self.toolchains.kinds.iter().find(|k| k.kind.id == kind_id) else {
            return;
        };
        let Some(found) = &state.discovery else {
            return;
        };
        let items = popup_items(state.kind, found, state.chosen.as_deref());
        popup.update(cx, |p, cx| p.set_items(items, cx));
    }

    /// "Add Rust Toolchain...": its folder, asked in the prompt under the
    /// toolbar (deferred: the prompt wants the window).
    fn ask_toolchain_folder(&mut self, kind: &'static str, cx: &mut Context<Self>) {
        let window = self.window;
        let this = cx.entity();
        cx.defer(move |cx| {
            let _ = window.update(cx, |_, window, cx| {
                this.update(cx, |this, cx| {
                    this.open_prompt(
                        PromptKind::ToolchainFolder { kind },
                        "",
                        Vec::new(),
                        window,
                        cx,
                    )
                })
            });
        });
    }

    /// The prompt's folder: a toolchain of `kind` there is added and chosen.
    pub(super) fn add_toolchain_folder(
        &mut self,
        kind_id: &'static str,
        text: &str,
        cx: &mut Context<Self>,
    ) {
        if text.trim().is_empty() {
            return;
        }
        let Some(ix) = self
            .toolchains
            .kinds
            .iter()
            .position(|k| k.kind.id == kind_id)
        else {
            return;
        };
        let kind = self.toolchains.kinds[ix].kind;
        let folder = typed_folder(text, &self.root);
        let Some(toolchain) = (kind.from_folder)(&folder) else {
            self.notify_error(
                &format!("No {} {} there", kind.name, noun_in_text(kind)),
                no_toolchain_words(kind, &folder),
                cx,
            );
            return;
        };
        let key = toolchain.key.clone();
        let state = &mut self.toolchains.kinds[ix];
        let found = state.discovery.get_or_insert_with(Discovery::default);
        if found.find(&key).is_none() {
            found.toolchains.push(toolchain);
        }
        state.probed = false;
        self.choose_toolchain(kind_id, &key, cx);
        self.probe_toolchains(ix, cx);
    }

    /// "Edit in settings.json": the workspace's `.weep/settings.json` with
    /// the `toolchains` key in it, opened at its brackets.
    fn edit_toolchains_setting(&mut self, cx: &mut Context<Self>) {
        match setting::prepare_workspace_edit(&self.root) {
            Ok((path, at)) => {
                self.open_path(path, false, cx);
                if let (Some(at), Some(editor)) = (at, self.active_editor().cloned()) {
                    editor.update(cx, |e, cx| e.select_range(at..at, cx));
                }
                self.focus_active_editor(cx);
            }
            Err(e) => self.notify_error("Cannot open the workspace settings", format!("{e:#}"), cx),
        }
    }

    /// "Edit in settings.json" for a kind with a list key of its own
    /// (Fleet's `nodejs.interpreters`): the user's settings file, as
    /// Fleet's link opens it, with the key in it and the caret in its
    /// brackets. A file without the key gets it as an edit in the editor,
    /// not on disk: nothing is saved that the user did not save.
    fn edit_toolchain_list(&mut self, key: &'static str, cx: &mut Context<Self>) {
        self.open_own_file(settings::settings_file(cx), "{\n}\n", cx);
        let Some(editor) = self.active_editor().cloned() else {
            return;
        };
        let text = editor.read(cx).document.read(cx).buffer.text();
        let caret = match list_key_insert(&text, key) {
            Some((at, insert, caret)) => {
                editor.update(cx, |e, cx| e.replace_range(at..at, &insert, cx));
                Some(caret)
            }
            None => weep_settings::workspace::key_offset(&text, key),
        };
        if let Some(at) = caret {
            editor.update(cx, |e, cx| e.select_range(at..at, cx));
        }
        self.focus_active_editor(cx);
    }

    /// A row was chosen: written to the workspace's settings, applied, the
    /// servers restarted.
    fn choose_toolchain(&mut self, kind_id: &str, key: &str, cx: &mut Context<Self>) {
        let Some(ix) = self
            .toolchains
            .kinds
            .iter()
            .position(|k| k.kind.id == kind_id)
        else {
            return;
        };
        let user = Self::settings(cx).toolchains();
        let user_key = setting::key_of(&user, kind_id).map(str::to_string);
        let state = &self.toolchains.kinds[ix];
        let detected = state
            .discovery
            .as_ref()
            .and_then(|d| d.detected.clone())
            .filter(|_| detected_runs_unchosen(state.kind));
        let entry = entry_for(key, user_key.as_deref(), detected.as_deref());
        let here = entry.is_some();
        if here == state.chosen_here && entry.clone().or(user_key.clone()) == state.chosen {
            return;
        }
        if let Err(e) = setting::write_workspace(&self.root, kind_id, entry.as_deref()) {
            self.notify_error("Cannot save the toolchain", format!("{e:#}"), cx);
            return;
        }
        let chosen = entry.or(user_key);
        let state = &mut self.toolchains.kinds[ix];
        state.chosen_here = here;
        state.chosen = chosen.clone();
        self.apply_toolchain(ix);
        self.restart_servers(cx);
        cx.notify();
    }

    pub(super) fn toolchain_overlays(&self) -> Option<AnyElement> {
        self.toolchains
            .popup
            .as_ref()
            .map(|(p, _)| p.clone().into_any_element())
    }
}

/// The toolchain actions on the workspace's root.
pub(in crate::workspace) fn actions(d: Div, cx: &Context<Workspace>) -> Div {
    d.on_action(cx.listener(Workspace::select_toolchain))
        .on_action(cx.listener(Workspace::choose_jdk))
}

#[cfg(test)]
mod tests {
    use super::*;
    use weep_toolchain::Toolchain;

    fn found() -> Discovery {
        let t = |key: &str, version: Option<&str>, cargo: &str| Toolchain {
            kind: "rust",
            key: key.into(),
            name: key.into(),
            version: version.map(Into::into),
            tools: vec![("cargo".into(), PathBuf::from(cargo))],
            ..Toolchain::default()
        };
        Discovery {
            toolchains: vec![
                t(
                    "stable-x86_64-unknown-linux-gnu",
                    Some("1.100.0"),
                    "/r/stable/bin/cargo",
                ),
                t("PATH", Some("1.95.0"), "/usr/bin/cargo"),
            ],
            detected: Some("PATH".into()),
            reason: Some("PATH".into()),
            missing: None,
        }
    }

    #[test]
    fn the_status_item_is_the_name_and_the_version() {
        let kind = weep_toolchain::kind("rust").unwrap();
        let s = status_words(kind, &found(), None);
        assert_eq!(s.text.as_ref(), "Rust 1.95.0");
        assert_eq!(s.tooltip.as_ref(), "Select Rust Toolchain...");
        let s = status_words(kind, &found(), Some("stable-x86_64-unknown-linux-gnu"));
        assert_eq!(s.text.as_ref(), "Rust 1.100.0");
        let s = status_words(kind, &found(), Some("nightly"));
        assert_eq!(s.text.as_ref(), "Rust: not found");
        let s = status_words(kind, &Discovery::default(), None);
        assert_eq!(s.text.as_ref(), "No Rust toolchain");
    }

    #[test]
    fn the_rows_check_the_one_in_use() {
        let kind = weep_toolchain::kind("rust").unwrap();
        let items = popup_items(kind, &found(), None);
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].name, "Rust 1.100.0");
        assert_eq!(items[0].path, "/r/stable/bin/cargo");
        assert!(!items[0].current && items[1].current);
        let mut missing = found();
        missing.missing = Some("1.70.0".into());
        missing.reason = Some("rust-toolchain.toml".into());
        let items = popup_items(kind, &missing, Some("stable-x86_64-unknown-linux-gnu"));
        assert!(items[0].current);
        assert_eq!(items[2].name, "Rust 1.70.0");
        assert!(items[2].missing && items[2].path.contains("rust-toolchain.toml"));
    }

    #[test]
    fn choosing_the_default_writes_no_entry() {
        assert_eq!(entry_for("PATH", None, Some("PATH")), None);
        assert_eq!(
            entry_for("stable", None, Some("PATH")).as_deref(),
            Some("stable")
        );
        // The user's own choice is what the workspace falls back to.
        assert_eq!(
            entry_for("PATH", Some("stable"), Some("PATH")).as_deref(),
            Some("PATH")
        );
        assert_eq!(entry_for("stable", Some("stable"), Some("PATH")), None);
    }

    #[test]
    fn a_typed_folder() {
        let root = Path::new("/w");
        assert_eq!(
            typed_folder(" /opt/rust ", root),
            PathBuf::from("/opt/rust")
        );
        assert_eq!(typed_folder("tc", root), PathBuf::from("/w/tc"));
        if let Some(home) = weep_toolchain::home() {
            assert_eq!(typed_folder("~/rust", root), home.join("rust"));
        }
    }

    /// M12: what the selector says of a kind is the kind's own.
    #[test]
    fn a_kinds_words_are_its_own() {
        let kind = crate::pack::toolchain_kinds()[0];
        assert_eq!(
            missing_words(Some(&(kind.install)("nightly"))),
            "WEEP installs no toolchain. To install it: rustup toolchain install nightly"
        );
        assert_eq!(missing_words(None), "WEEP installs no toolchain.");
        assert_eq!(
            no_toolchain_words(kind, Path::new("/opt/x")),
            "/opt/x holds no bin/cargo or bin/rustc"
        );
        // Another kind's: its own programs, line and noun (the web
        // pack's Node.js, in Fleet's words).
        let node = weep_toolchain::kind("node").unwrap();
        assert_eq!(
            no_toolchain_words(node, Path::new("/n")),
            "/n holds no bin/node"
        );
        let none = status_words(node, &Discovery::default(), None);
        assert_eq!(none.text.as_ref(), "No Node.js interpreter");
        assert_eq!(none.tooltip.as_ref(), "Select Node.js Interpreter...");
        assert!((node.install)("22").starts_with("nvm install 22"));
        let found = Discovery {
            toolchains: vec![Toolchain {
                kind: "node",
                key: "PATH".into(),
                version: Some("24.22.3".into()),
                tools: vec![("node".into(), PathBuf::from("/usr/bin/node"))],
                ..Toolchain::default()
            }],
            detected: Some("PATH".into()),
            ..Discovery::default()
        };
        // Fleet's item: "Node.js 24.22.3".
        assert_eq!(
            status_words(node, &found, None).text.as_ref(),
            "Node.js 24.22.3"
        );
        let items = popup_items(node, &found, None);
        assert_eq!(
            (items[0].name.as_str(), items[0].path.as_str()),
            ("Node.js 24.22.3", "/usr/bin/node")
        );
    }

    /// A kind whose programs do not read the workspace's pin gets the
    /// detected toolchain where nothing is chosen, but only with a file
    /// of the kind in the workspace; Rust's never does.
    #[test]
    fn the_detected_toolchain_is_applied_for_a_kind_that_follows_the_pin() {
        let node = weep_toolchain::kind("node").unwrap();
        let rust = weep_toolchain::kind("rust").unwrap();
        let t = |key: &str| Toolchain {
            key: key.into(),
            ..Toolchain::default()
        };
        let found = Discovery {
            toolchains: vec![t("PATH"), t("nvm:20.11.0")],
            detected: Some("nvm:20.11.0".into()),
            ..Discovery::default()
        };
        let key = |kind, chosen: Option<&str>, present| {
            applied(kind, Some(&found), chosen, present).map(|t| t.key)
        };
        assert_eq!(key(node, None, true).as_deref(), Some("nvm:20.11.0"));
        assert_eq!(key(node, None, false), None, "quiet until a file is there");
        assert_eq!(key(node, Some("PATH"), true).as_deref(), Some("PATH"));
        assert_eq!(key(node, Some("PATH"), false).as_deref(), Some("PATH"));
        assert_eq!(key(node, Some("gone"), true), None);
        assert_eq!(key(rust, None, true), None, "rustup's proxies read the pin");
        assert_eq!(key(rust, Some("PATH"), true).as_deref(), Some("PATH"));
        assert_eq!(applied(node, None, None, true), None);
    }

    /// The JDK aligns with the .NET SDK (the owner's decision of
    /// 2026-12-22, `docs/java.md` point 10): with nothing chosen the
    /// detected toolchain is shown in the item and checked in the selector
    /// but applied to nothing, a Java file in the workspace or not; a
    /// chosen one is applied as before.
    #[test]
    fn the_detected_jdk_is_shown_but_applied_only_when_chosen() {
        for id in ["jdk", "dotnet"] {
            let kind = weep_toolchain::kind(id).unwrap();
            let t = |key: &str, version: &str| Toolchain {
                kind: kind.id,
                key: key.into(),
                version: Some(version.into()),
                ..Toolchain::default()
            };
            let found = Discovery {
                toolchains: vec![t("/jdk-21", "21.0.5"), t("/jdk-17", "17.0.13")],
                detected: Some("/jdk-17".into()),
                reason: Some(".sdkmanrc".into()),
                ..Discovery::default()
            };
            let key = |chosen: Option<&str>, present| {
                applied(kind, Some(&found), chosen, present).map(|t| t.key)
            };
            assert_eq!(
                key(None, true),
                None,
                "{id}: nothing chosen, nothing applied"
            );
            assert_eq!(key(None, false), None);
            assert_eq!(key(Some("/jdk-21"), true).as_deref(), Some("/jdk-21"));
            assert_eq!(key(Some("/jdk-17"), false).as_deref(), Some("/jdk-17"));
            assert_eq!(key(Some("gone"), true), None);
            // Still shown: the item's version and the selector's check are
            // the detected one's.
            let s = status_words(kind, &found, None);
            assert_eq!(s.text.as_ref(), format!("{} 17.0.13", kind.name));
            let items = popup_items(kind, &found, None);
            assert!(items[1].current && !items[0].current);
        }
        // Choosing the detected JDK writes its entry (else it would stay
        // unapplied); the detected .NET install, Rust toolchain or Node.js
        // runs anyway, and writes none.
        let jdk = weep_toolchain::kind("jdk").unwrap();
        assert!(!detected_runs_unchosen(jdk));
        for id in ["dotnet", "rust", "node", "python", "go"] {
            assert!(
                detected_runs_unchosen(weep_toolchain::kind(id).unwrap()),
                "{id}"
            );
        }
        // A pin nothing installed meets is still said with nothing chosen.
        let kind = weep_toolchain::kind("jdk").unwrap();
        let found = Discovery {
            toolchains: vec![Toolchain {
                kind: "jdk",
                key: "/jdk-21".into(),
                version: Some("21.0.5".into()),
                ..Toolchain::default()
            }],
            detected: Some("/jdk-21".into()),
            reason: Some(".sdkmanrc".into()),
            missing: Some("17.0.12-tem".into()),
        };
        assert_eq!(applied(kind, Some(&found), None, true), None);
        assert_eq!(
            status_words(kind, &found, None).tooltip.as_ref(),
            "Select Java JDK... (.sdkmanrc asks for 17.0.12-tem, which is not installed)"
        );
        assert!(popup_items(kind, &found, None)[1].missing);
    }

    /// The .NET SDK's kind: an install whose host resolves no SDK for
    /// the workspace's `global.json` shows the version asked for, missing.
    #[test]
    fn a_global_json_no_sdk_satisfies_is_the_items_words() {
        let kind = weep_toolchain::kind("dotnet").unwrap();
        let t = Toolchain {
            kind: "dotnet",
            key: "/usr/share/dotnet".into(),
            ..Toolchain::default()
        };
        let mut found = Discovery {
            toolchains: vec![t],
            detected: Some("/usr/share/dotnet".into()),
            ..Discovery::default()
        };
        assert_eq!(status_words(kind, &found, None).text.as_ref(), ".NET");
        assert_eq!(
            status_words(kind, &found, None).tooltip.as_ref(),
            "Select .NET SDK..."
        );
        found.missing = Some("99.0.100".into());
        found.reason = Some("global.json".into());
        assert_eq!(
            status_words(kind, &found, None).text.as_ref(),
            ".NET 99.0.100: not installed"
        );
        let items = popup_items(kind, &found, None);
        assert_eq!(items[1].name, ".NET 99.0.100");
        assert_eq!(items[1].path, "not installed (global.json)");
        found.toolchains[0].version = Some("10.0.404".into());
        assert_eq!(
            status_words(kind, &found, None).text.as_ref(),
            ".NET 10.0.404"
        );
        assert_eq!(
            status_words(kind, &Discovery::default(), None)
                .text
                .as_ref(),
            "No .NET SDK"
        );
        assert_eq!(kind.list_key, Some("dotnet.dotnetCli"));
    }

    /// The Python pack: a row says what tells it apart beside its version
    /// (the kind's tag); one without a tag reads as before.
    #[test]
    fn a_rows_tag_follows_its_version() {
        let python = weep_toolchain::kind("python").unwrap();
        let t = |key: &str, tag: Option<&str>| Toolchain {
            kind: "python",
            key: key.into(),
            version: Some("3.13.18".into()),
            tag: tag.map(Into::into),
            tools: vec![("python".into(), PathBuf::from(format!("{key}/bin/python")))],
            ..Toolchain::default()
        };
        let found = Discovery {
            toolchains: vec![
                t("/p/poetry-env", Some("Poetry")),
                t("/p/pipenv-env", Some("pipenv")),
                t("/c/envs/sci", Some("conda: sci")),
                t("/usr", None),
            ],
            detected: Some("/p/poetry-env".into()),
            ..Discovery::default()
        };
        let items = popup_items(python, &found, None);
        let names: Vec<&str> = items.iter().map(|i| i.name.as_str()).collect();
        assert_eq!(
            names,
            [
                "Python 3.13.18 (Poetry)",
                "Python 3.13.18 (pipenv)",
                "Python 3.13.18 (conda: sci)",
                "Python 3.13.18"
            ]
        );
        assert!(items[0].current);
        assert_eq!(items[1].path, "/p/pipenv-env/bin/python");
    }

    /// What a start says when the toolchain applied went: the program
    /// gone, and the one found in its place with why, or how to choose.
    #[test]
    fn a_gone_toolchain_is_said_with_what_replaces_it() {
        let python = weep_toolchain::kind("python").unwrap();
        let t = |key: &str, version: Option<&str>, tag: Option<&str>| Toolchain {
            kind: "python",
            key: key.into(),
            version: version.map(Into::into),
            tag: tag.map(Into::into),
            home: Some(PathBuf::from(key)),
            tools: vec![("python".into(), PathBuf::from(format!("{key}/bin/python3")))],
            ..Toolchain::default()
        };
        let gone = t("/w/.venv", Some("3.12.4"), Some("venv"));
        let now = t("/usr", Some("3.13.18"), Some("system"));
        assert_eq!(
            gone_words(python, &gone, Some(&now), Some("PATH")),
            "/w/.venv/bin/python3 is gone (deleted, or a link to one that was); \
             found again: Python 3.13.18 (system), /usr/bin/python3 (PATH)"
        );
        assert_eq!(
            gone_words(python, &gone, None, None),
            "/w/.venv/bin/python3 is gone (deleted, or a link to one that was), \
             and none is used in its place. Choose one: Select Python Interpreter..."
        );
    }

    /// The Go pack's rung 2: Fleet's words, `go version`'s ("Go
    /// go1.26.10 linux/amd64"); a `go` line nothing installed meets is
    /// said in the tooltip and as the selector's missing row.
    #[test]
    fn gos_item_is_go_versions_words_and_a_newer_go_line_is_said() {
        let kind = weep_toolchain::kind("go").unwrap();
        let t = Toolchain {
            kind: "go",
            key: "/usr/local/go".into(),
            version: Some("go1.26.10 linux/amd64".into()),
            ..Toolchain::default()
        };
        let mut found = Discovery {
            toolchains: vec![t],
            detected: Some("/usr/local/go".into()),
            reason: Some("PATH".into()),
            ..Discovery::default()
        };
        let s = status_words(kind, &found, None);
        assert_eq!(s.text.as_ref(), "Go go1.26.10 linux/amd64");
        assert_eq!(s.tooltip.as_ref(), "Select Go SDK...");
        found.missing = Some("go1.99".into());
        found.reason = Some("go.mod".into());
        let s = status_words(kind, &found, None);
        assert_eq!(s.text.as_ref(), "Go go1.26.10 linux/amd64");
        assert_eq!(
            s.tooltip.as_ref(),
            "Select Go SDK... (go.mod asks for go1.99, which is not installed)"
        );
        let items = popup_items(kind, &found, None);
        assert_eq!(items[0].name, "Go go1.26.10 linux/amd64");
        assert_eq!(
            (items[1].name.as_str(), items[1].path.as_str()),
            ("Go go1.99", "not installed (go.mod)")
        );
        assert_eq!(kind.list_key, Some("go.roots"));
        assert!(kind.follows_pin);
    }

    /// The Java and Kotlin pack's rung 2: the JDK's item is its `release`
    /// file's version; a row says its vendor; a pin nothing installed
    /// meets is said with its install line.
    #[test]
    fn the_jdks_item_is_its_release_files_version_and_a_pin_is_said() {
        let kind = weep_toolchain::kind("jdk").unwrap();
        let t = Toolchain {
            kind: "jdk",
            key: "/usr/lib/jvm/temurin-21".into(),
            version: Some("21.0.5".into()),
            tag: Some("Eclipse Adoptium".into()),
            tools: vec![("java".into(), "/usr/lib/jvm/temurin-21/bin/java".into())],
            ..Toolchain::default()
        };
        let mut found = Discovery {
            toolchains: vec![t],
            detected: Some("/usr/lib/jvm/temurin-21".into()),
            reason: Some("JAVA_HOME".into()),
            ..Discovery::default()
        };
        let s = status_words(kind, &found, None);
        assert_eq!(s.text.as_ref(), "Java 21.0.5");
        assert_eq!(s.tooltip.as_ref(), "Select Java JDK...");
        let items = popup_items(kind, &found, None);
        assert_eq!(items[0].name, "Java 21.0.5 (Eclipse Adoptium)");
        assert_eq!(items[0].path, "/usr/lib/jvm/temurin-21/bin/java");
        found.missing = Some("17.0.12-tem".into());
        found.reason = Some(".sdkmanrc".into());
        let s = status_words(kind, &found, None);
        assert_eq!(
            s.tooltip.as_ref(),
            "Select Java JDK... (.sdkmanrc asks for 17.0.12-tem, which is not installed)"
        );
        let items = popup_items(kind, &found, None);
        assert_eq!(
            (items[1].name.as_str(), items[1].path.as_str()),
            ("Java 17.0.12-tem", "not installed (.sdkmanrc)")
        );
        assert_eq!(
            missing_words(Some(&(kind.install)("17.0.12-tem"))),
            "WEEP installs no toolchain. To install it: sdk install java 17.0.12-tem"
        );
        assert_eq!(kind.list_key, Some("java.runtimes"));
        assert!(!kind.follows_pin);
        assert!(crate::pack::toolchain_kinds().iter().any(|k| k.id == "jdk"));
        assert!(crate::pack::kind_owns(kind, "src/Main.java"));
        assert!(crate::pack::kind_owns(kind, "src/App.kt"));
        assert!(!crate::pack::kind_owns(kind, "build.gradle.kts"));
        assert!(!crate::pack::kind_owns(kind, "pom.xml"));
    }

    #[test]
    fn fleets_interpreters_key_lists_paths() {
        let value = serde_json::json!([
            "/opt/node-22/bin/node",
            {"path": " ~/node "},
            {"name": "no path"},
            "",
            7
        ]);
        assert_eq!(
            listed_paths(Some(&value)),
            [
                PathBuf::from("/opt/node-22/bin/node"),
                PathBuf::from("~/node")
            ]
        );
        assert!(listed_paths(None).is_empty());
        // "One or more" (Fleet's `dotnet.dotnetCli`): a lone path is one.
        assert_eq!(
            listed_paths(Some(&serde_json::json!(" /usr/bin/dotnet "))),
            [PathBuf::from("/usr/bin/dotnet")]
        );
        assert!(listed_paths(Some(&serde_json::json!(7))).is_empty());
        assert_eq!(
            weep_toolchain::kind("node").unwrap().list_key,
            Some("nodejs.interpreters")
        );
        assert_eq!(weep_toolchain::kind("rust").unwrap().list_key, None);
    }

    #[test]
    fn the_list_key_goes_into_the_settings_text_as_an_edit() {
        let key = "nodejs.interpreters";
        let apply = |text: &str| {
            let (at, insert, caret) = list_key_insert(text, key)?;
            let mut chars: Vec<char> = text.chars().collect();
            chars.splice(at..at, insert.chars());
            let out: String = chars.iter().collect();
            let before: String = chars[..caret].iter().collect();
            Some((out, before.ends_with('[')))
        };
        assert_eq!(
            apply("{\n}\n"),
            Some(("{\n  \"nodejs.interpreters\": []\n}\n".to_string(), true))
        );
        assert_eq!(
            apply("{\n  \"theme\": \"dark\"\n}\n"),
            Some((
                "{\n  \"nodejs.interpreters\": [],\n  \"theme\": \"dark\"\n}\n".to_string(),
                true
            ))
        );
        // Chars, not bytes, before the brace.
        assert!(
            apply("// für\n{}").is_some_and(|(out, caret)| out.starts_with("// für\n{\n") && caret)
        );
        // There already, or no object: nothing to insert.
        assert_eq!(apply("{\"nodejs.interpreters\": [\"/x\"]}"), None);
        assert_eq!(apply(""), None);
    }
}
