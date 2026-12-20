//! The Plugins tab's side of the workspace (`plugins_view.rs`,
//! `docs/plugins.md`, step 4): `open-plugins` (one tab a workspace, as the
//! Keymap tab), its menus, Remove with Fleet's confirm dialog,
//! `weep/install-pack` as a path prompt like `open`'s (a pack installed
//! over one of its id updates it in place), Mark as Required for
//! Workspace, and the notifications: a pack refused at start (once a run,
//! in the first window) and a workspace's `weep.packs.recommended` naming
//! packs that are not on (once a workspace and list), each with a link to
//! the tab. A switch, an install and a removal take effect at once
//! (`pack_live.rs`). Step 6: Install from the pack index
//! (`weep-pack-index`, off the main thread), the gear's Refresh Index,
//! and the index's link to its setting.

use super::*;
use crate::actions::{InstallPack, OpenPlugins};
use crate::dialog::DialogButton;
use crate::menu::MenuEntry;
use crate::plugins_view::{PluginsView, PluginsViewEvent};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};

/// The refusals at start were said (in the first window that opened).
static REFUSALS_SAID: AtomicBool = AtomicBool::new(false);

/// The file in WEEP's config folder holding the recommendations said, a
/// line per workspace and list (`plugins_view::said_key`).
const RECOMMENDED_SAID: &str = "packs-recommended-said";

/// The link every pack notification carries.
fn plugins_link() -> (SharedString, crate::notifications::LinkFn) {
    let open: crate::notifications::LinkFn = Rc::new(|window, cx| {
        window.dispatch_action(Box::new(OpenPlugins), cx);
    });
    ("Plugins".into(), open)
}

impl Workspace {
    /// `open-plugins`: the Plugins tab in the active split, an open one
    /// activated.
    pub(super) fn open_plugins(
        &mut self,
        _: &OpenPlugins,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.plugins_tab(window, cx);
    }

    fn plugins_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Entity<PluginsView> {
        let docked = self.docked.iter().find_map(|(_, tab)| match &tab.view {
            TabView::Plugins(v) => Some((tab.id(), v.clone())),
            _ => None,
        });
        if let Some((id, view)) = docked {
            if self.reveal_docked(id, cx) {
                return view;
            }
        }
        for p in 0..self.panes.len() {
            let found = self.panes[p]
                .tabs
                .iter()
                .enumerate()
                .find_map(|(ix, t)| match &t.view {
                    TabView::Plugins(v) => Some((ix, v.clone())),
                    _ => None,
                });
            if let Some((ix, view)) = found {
                self.activate_tab(p, ix, window, cx);
                return view;
            }
        }
        let view = cx.new(PluginsView::new);
        let root = self.root.clone();
        view.update(cx, |v, cx| v.set_root(root, cx));
        cx.subscribe(
            &view,
            |this, view, event: &PluginsViewEvent, cx| match event {
                PluginsViewEvent::RowMenu { id, at } => {
                    this.plugins_row_menu(view, id.clone(), *at, cx)
                }
                PluginsViewEvent::More { at } => this.plugins_more(view, *at, cx),
                PluginsViewEvent::Remove { id } => this.remove_pack(id.clone(), cx),
                PluginsViewEvent::Install { id } => this.install_from_index(view, id.clone(), cx),
                PluginsViewEvent::IndexSettings => {
                    let window = this.window;
                    let weak = cx.weak_entity();
                    cx.defer(move |cx| {
                        let _ = window.update(cx, |_, window, cx| {
                            let _ = weak.update(cx, |this, cx| this.show_index_setting(window, cx));
                        });
                    });
                }
                PluginsViewEvent::Switched { name, on } => {
                    this.notify(
                        Level::Info,
                        crate::pack_live::switched_words(name, *on),
                        None,
                        cx,
                    );
                }
                PluginsViewEvent::Required { id, required } => {
                    this.mark_required(id, *required, cx)
                }
            },
        )
        .detach();
        let p = self.active_pane;
        let pane = &mut self.panes[p];
        pane.tabs.push(Tab {
            view: TabView::Plugins(view.clone()),
            preview: false,
        });
        pane.active = Some(pane.tabs.len() - 1);
        pane.scroll.scroll_to_item(pane.tabs.len() - 1);
        self.focus_editor_now(window, cx);
        self.after_activate(cx);
        view
    }

    /// Every open Plugins tab, read again.
    pub(super) fn refresh_plugins(&mut self, cx: &mut Context<Self>) {
        let views: Vec<Entity<PluginsView>> = self
            .panes
            .iter()
            .flat_map(|pane| pane.tabs.iter().map(|tab| &tab.view))
            .chain(self.docked.iter().map(|(_, tab)| &tab.view))
            .filter_map(|view| match view {
                TabView::Plugins(v) => Some(v.clone()),
                _ => None,
            })
            .collect();
        for view in views {
            view.update(cx, |v, cx| v.refresh(cx));
        }
    }

    /// A row's "...": Enable or Disable, and Remove for a user's pack
    /// (Fleet's rows are Mark as Required for Workspace and Remove).
    fn plugins_row_menu(
        &mut self,
        view: Entity<PluginsView>,
        id: String,
        at: Point<Pixels>,
        cx: &mut Context<Self>,
    ) {
        let Some(row) = view.read(cx).row(&id).cloned() else {
            return;
        };
        let mut entries = Vec::new();
        let (bundled, on) = (row.bundled, !row.on);
        let label = if row.on { "Disable" } else { "Enable" };
        let switch_id = id.clone();
        let switched = view.clone();
        let this = cx.weak_entity();
        let name = row.name.clone();
        entries.push(MenuEntry::custom(label, move |_, cx| {
            crate::plugins_view::switch(&switch_id, bundled, on, cx);
            switched.update(cx, |v, cx| v.refresh(cx));
            let name = name.clone();
            let _ = this.update(cx, |w, cx| {
                let words = crate::pack_live::switched_words(&name, on);
                w.notify(Level::Info, words, None, cx);
            });
        }));
        // Fleet's first entry: the workspace's own list, enabling nothing.
        let required = view.read(cx).is_required(&id);
        let mark = if required {
            "Unmark as Required for Workspace"
        } else {
            "Mark as Required for Workspace"
        };
        let this = cx.weak_entity();
        let mark_id = id.clone();
        entries.insert(
            0,
            MenuEntry::custom(mark, move |_, cx| {
                let id = mark_id.clone();
                let _ = this.update(cx, |w, cx| w.mark_required(&id, !required, cx));
            }),
        );
        if !row.bundled {
            let this = cx.weak_entity();
            entries.push(MenuEntry::custom("Remove", move |_, cx| {
                let id = id.clone();
                let _ = this.update(cx, |w, cx| w.remove_pack(id, cx));
            }));
        }
        let focus = Some(view.read(cx).focus_handle(cx));
        self.open_menu(entries, at, focus, cx);
    }

    /// Mark as Required for Workspace (`required`) or Unmark: pack `id`
    /// written into, or taken out of, the workspace's own
    /// `weep.packs.recommended` (`.weep/settings.json`, through
    /// `weep-folder`'s write rules: read over `.fleet`'s, written to
    /// `.weep`'s alone). It enables nothing.
    fn mark_required(&mut self, id: &str, required: bool, cx: &mut Context<Self>) {
        let list = crate::plugins_view::required_in(&self.root, cx);
        let value = crate::plugins_view::required_after(&list, id, required);
        let root = self.root.clone();
        crate::settings::set_workspace_value(&root, "weep.packs.recommended", value, cx);
        self.refresh_plugins(cx);
    }

    /// The gear beside the field: Install from Disk...
    fn plugins_more(
        &mut self,
        view: Entity<PluginsView>,
        at: Point<Pixels>,
        cx: &mut Context<Self>,
    ) {
        let mut entries = vec![MenuEntry::custom("Install from Disk...", |window, cx| {
            window.dispatch_action(Box::new(InstallPack), cx);
        })];
        // The index asked again, whatever its kept copy's age: only while
        // the user's own settings have it on.
        if view.read(cx).index_on() {
            let again = view.clone();
            entries.push(MenuEntry::custom("Refresh Index", move |_, cx| {
                again.update(cx, |v, cx| v.fetch_index(true, cx));
            }));
        }
        let focus = Some(view.read(cx).focus_handle(cx));
        self.open_menu(entries, at, focus, cx);
    }

    /// Remove, after Fleet's confirm dialog: the pack's folder goes, and
    /// its id leaves `weep.packs.enabled`.
    fn remove_pack(&mut self, id: String, cx: &mut Context<Self>) {
        let name = crate::plugins_view::current_rows(cx)
            .into_iter()
            .find(|r| r.id == id)
            .map_or_else(|| id.clone(), |r| r.name);
        self.confirm(
            format!("Remove {name}?"),
            Some("Its folder in WEEP's packs folder is deleted.".into()),
            vec![
                DialogButton::dangerous("Remove"),
                DialogButton::secondary("Cancel"),
            ],
            cx,
            move |this, ix, cx| {
                if ix != 0 {
                    return;
                }
                let Some(dir) = weep_pack::user_packs_dir() else {
                    return;
                };
                match weep_pack::install::remove(&dir, &id) {
                    Ok(()) => this.notify(Level::Success, format!("Removed {name}"), None, cx),
                    Err(e) => this.notify_error(&format!("Cannot remove {name}"), e, cx),
                }
                if let Some(file) = weep_pack::Granted::file() {
                    let mut granted = weep_pack::Granted::read(&file);
                    if granted.of(&id).is_some() {
                        granted.forget(&id);
                        let _ = granted.write(&file);
                    }
                }
                // Off, and gone from the run at once (a settings write
                // follows the packs; with nothing to write, they follow
                // the folder now).
                crate::plugins_view::switch(&id, false, false, cx);
                crate::pack_live::reload_now(cx);
                this.refresh_plugins(cx);
            },
        );
    }

    /// The index's link: the Settings tab at its "Pack Index" group.
    fn show_index_setting(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open_settings(&crate::actions::OpenSettings, window, cx);
        let group = crate::plugins_view::INDEX_SETTINGS_GROUP;
        for pane in &self.panes {
            for tab in &pane.tabs {
                if let TabView::Settings(view) = &tab.view {
                    view.update(cx, |view, cx| view.show_group(group, cx));
                }
            }
        }
    }

    /// Install from the index, on the user's click: downloaded and checked
    /// against the entry's size and SHA-256 off the main thread, then
    /// installed as Install from Disk installs, and left off. The gate is
    /// the user's own settings' now; off, nothing is asked.
    fn install_from_index(
        &mut self,
        view: Entity<PluginsView>,
        id: String,
        cx: &mut Context<Self>,
    ) {
        let Some(entry) = view.read(cx).entry(&id) else {
            return;
        };
        let gate = crate::plugins_view::gate_now(cx);
        let Some(dir) = weep_pack::user_packs_dir() else {
            self.notify_error(
                &format!("Cannot install {}", entry.name),
                "WEEP has no config folder here".to_string(),
                cx,
            );
            return;
        };
        view.update(cx, |v, cx| v.set_installing(&id, true, cx));
        let name = entry.name.clone();
        let job = cx.background_spawn(async move {
            weep_pack_index::install(
                &gate,
                &entry,
                &dir,
                &crate::pack_host::check_full,
                weep_pack_index::ARCHIVE_TIMEOUT,
            )
        });
        cx.spawn(async move |this, cx| {
            let result = job.await;
            let _ = this.update(cx, |this, cx| {
                view.update(cx, |v, cx| v.set_installing(&id, false, cx));
                match result {
                    Ok(done) => {
                        this.pack_installed(&done, cx);
                        this.refresh_plugins(cx);
                        view.update(cx, |v, cx| v.select_id(&done.id, cx));
                    }
                    Err(reasons) => {
                        this.notify_error(&format!("Cannot install {name}"), reasons.join("\n"), cx)
                    }
                }
            });
        })
        .detach();
    }

    /// A pack installed, from disk or the index: a new one left off (even
    /// if an old entry enables the id), an update kept on or off unless it
    /// asks for more (then off until enabled again), and the run follows
    /// at once.
    fn pack_installed(&mut self, done: &weep_pack::install::Installed, cx: &mut Context<Self>) {
        let (title, text) = crate::pack_live::installed_words(done, cx);
        if !done.updated || done.widens() {
            crate::plugins_view::switch(&done.id, false, false, cx);
        }
        crate::pack_live::reload_now(cx);
        self.notify(Level::Success, title, Some(text), cx);
    }

    /// `weep/install-pack`: the path prompt, on the home folder.
    pub(super) fn install_pack_prompt(
        &mut self,
        _: &InstallPack,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let base = crate::open_path::home().unwrap_or_else(|| self.root.clone());
        let initial = crate::open_path::initial_text(&base);
        self.open_prompt(
            PromptKind::InstallPack { base },
            &initial,
            Vec::new(),
            window,
            cx,
        );
    }

    /// The path entered: checked and installed off the main thread; the
    /// prompt stays open with the reason when it cannot be, and closes
    /// once it is, the Plugins tab showing the new pack.
    pub(super) fn install_entered(
        &mut self,
        prompt: Entity<Prompt>,
        base: PathBuf,
        text: String,
        cx: &mut Context<Self>,
    ) {
        let home = crate::open_path::home();
        let Some(source) = crate::open_path::resolve(&text, &base, home.as_deref()) else {
            prompt.update(cx, |p, cx| p.set_error(crate::open_path::NOT_FOUND, cx));
            return;
        };
        let Some(dir) = weep_pack::user_packs_dir() else {
            prompt.update(cx, |p, cx| {
                p.set_error("WEEP has no config folder here", cx)
            });
            return;
        };
        let job = cx.background_spawn(async move {
            weep_pack::install::install_checked(&source, &dir, &crate::pack_host::check_full)
        });
        cx.spawn(async move |this, cx| {
            let result = job.await;
            let _ = this.update(cx, |this, cx| match result {
                Ok(done) => {
                    if this.prompt.as_ref() == Some(&prompt) {
                        this.prompt = None;
                    }
                    this.pack_installed(&done, cx);
                    let window = this.window;
                    let id = done.id.clone();
                    let weak = cx.weak_entity();
                    cx.defer(move |cx| {
                        let _ = window.update(cx, |_, window, cx| {
                            let _ = weak.update(cx, |this, cx| {
                                let view = this.plugins_tab(window, cx);
                                view.update(cx, |v, cx| {
                                    v.refresh(cx);
                                    v.select_id(&id, cx);
                                });
                            });
                        });
                    });
                    cx.notify();
                }
                Err(reasons) => {
                    let text = reasons.join("; ");
                    prompt.update(cx, |p, cx| p.set_error(text, cx));
                }
            });
        })
        .detach();
    }

    /// At a window's start: the packs refused at start (once a run), and
    /// this workspace's recommendation of packs that are not on (once a
    /// workspace and list), each a notification linking to the tab.
    pub(super) fn tell_packs(&mut self, cx: &mut Context<Self>) {
        let start = crate::plugins_view::at_start();
        if !start.refused.is_empty() && !REFUSALS_SAID.swap(true, Ordering::SeqCst) {
            for refusal in &start.refused {
                let (title, text) = crate::plugins_view::refusal_words(refusal);
                self.notifications.update(cx, |n, cx| {
                    n.push_linked(Level::Error, title, Some(text), plugins_link(), cx)
                });
            }
        }
        let Ok(layer) = weep_settings::workspace::read(&self.root) else {
            return;
        };
        let now = crate::plugins_view::selection_now(cx);
        let ids = weep_pack::recommended(&layer, &now);
        if ids.is_empty() {
            return;
        }
        let Some(config) = weep_settings::weep_config_dir() else {
            return;
        };
        let file = config.join(RECOMMENDED_SAID);
        let said = std::fs::read_to_string(&file).unwrap_or_default();
        let key = crate::plugins_view::said_key(&self.root, &ids);
        let Some(text) = crate::plugins_view::mark_said(&said, &key) else {
            return;
        };
        let _ = std::fs::create_dir_all(&config).and_then(|()| std::fs::write(&file, text));
        let title = crate::plugins_view::recommended_words(&ids);
        self.notifications.update(cx, |n, cx| {
            n.push_linked(
                Level::Info,
                title,
                Some("Only your own settings turn a pack on.".into()),
                plugins_link(),
                cx,
            )
        });
    }
}
