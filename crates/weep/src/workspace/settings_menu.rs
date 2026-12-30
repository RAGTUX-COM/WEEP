//! The toolbar gear's menu and what it opens (`docs/fleet-probe.md`,
//! "Settings menu and Keymap"): Fleet's rows Settings (`open-settings`),
//! Keymap (`select-keymap`), Theme (`select-theme`) and Configure
//! Workspace... (`weep/configure-workspace`, WEEP's own id: Fleet's row has
//! none), each with its icon, the menu hanging from the toolbar's bottom
//! with its right edge on the island's. Plugins (`open-plugins`) opens the
//! Plugins tab with the installed packs (`plugins_view.rs`). Fleet's What's
//! New and License Manager rows have nothing behind them in WEEP and are
//! left out.
//! Configure Workspace... opens the Settings tab, an open one reused, on
//! the workspace scope; Fleet also selects Toolchains in its tree, the page
//! left at its top, which WEEP does not yet.
//!
//! The Keymap and Theme selectors are `selector_popup.rs`. The Keymap
//! selector lists the current preset first; a choice writes the `keymap`
//! setting into WEEP's file, which binds the keymap again
//! (`keymap::refresh`); its last row, "Edit Keymap...", opens the Keymap
//! tab (`open-keymap`), whose row menus are here: the Fleet style's "⋮"
//! per action, and the table style's per entry (Replace,
//! Add, Edit When..., Show Same Shortcuts, Copy Action ID,
//! Reset, Remove or Restore), each edit of the user's `keymap.json` made
//! through `weep_keymap::user` with the entry's own spelling and
//! `weep.when`, as is the shortcut dialog's Save. A vim row of the table
//! (`keymap_view/vim_rows.rs`) has its own menu, Edit Vim RC File, Show
//! Same Shortcuts and Copy Action ID, and never reaches those edits; with
//! vim mode on the dialog's conflicts name the Ctrl chords vim takes in
//! the editor. The Theme selector
//! previews: each row the selection moves onto is written as `theme`, and
//! Escape writes the first one back, as Fleet does.

use super::*;
use crate::actions::{ConfigureWorkspace, OpenKeymap, SelectKeymap, SelectTheme, ShowSettingsMenu};
use crate::dialog::DialogButton;
use crate::keymap_view::{KeymapView, KeymapViewEvent};
use crate::menu::{MenuEntry, MenuIcon};
use crate::selector_popup::{Choice, Entry, SelectorEvent, SelectorPopup};
use crate::shortcut_dialog::{ShortcutDialog, ShortcutEvent};
use gpui::AnyElement;

/// Which setting the open selector writes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Selects {
    Keymap,
    Theme,
    /// The HTTP client's environment (`workspace/http.rs`): no setting,
    /// the workspace's own choice.
    HttpEnvironment,
}

impl Selects {
    fn key(self) -> &'static str {
        match self {
            Selects::Keymap => "keymap",
            Selects::Theme => "theme",
            Selects::HttpEnvironment => "",
        }
    }
}

/// The Theme selector's rows as Fleet lists them: Fleet Dark, Fleet
/// Light, Sync with OS (`settings.rs`: Fleet Dark or Fleet Light by the
/// system's appearance), a rule, "Custom themes" with Dark Purple, then the
/// theme files in WEEP's and Fleet's `themes` folders by their file names.
/// Fleet's "Edit Color Theme..." has nothing behind it in WEEP.
fn theme_entries() -> Vec<Entry> {
    let choice = |key: &str, name: &str| {
        Entry::Choice(Choice {
            key: key.to_string(),
            name: name.to_string(),
        })
    };
    let mut entries = vec![
        choice("dark", "Fleet Dark"),
        choice("light", "Fleet Light"),
        choice(crate::settings::SYNC_WITH_OS, "Sync with OS"),
        Entry::Separator,
        Entry::Header("Custom themes".into()),
        choice("dark_purple", "Dark Purple"),
    ];
    let dirs = [
        weep_settings::weep_config_dir(),
        weep_settings::fleet_config_dir(),
    ];
    let mut found: Vec<String> = dirs
        .into_iter()
        .flatten()
        .filter_map(|d| std::fs::read_dir(d.join("themes")).ok())
        .flat_map(|entries| entries.flatten())
        .filter_map(|e| {
            let path = e.path();
            (path.extension()? == "json").then(|| path.file_stem()?.to_str().map(str::to_string))?
        })
        .filter(|stem| !["dark", "light", "dark_purple"].contains(&stem.as_str()))
        .collect();
    found.sort();
    found.dedup();
    entries.extend(found.iter().map(|stem| choice(stem, stem)));
    entries
}

impl Workspace {
    /// `weep/show-settings-menu`: the gear's menu.
    pub(super) fn show_settings_menu(
        &mut self,
        _: &ShowSettingsMenu,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let m = *cx.global::<Metrics>();
        let theme = cx.global::<Theme>().clone();
        let viewport = window.viewport_size();
        let position = if crate::skin::Skin::current(cx) == crate::skin::Skin::Tui {
            // Under the bar, its right edge on the gear's cell.
            let gear = self.settings_bounds.get();
            let right = if gear.size.width > px(0.) {
                gear.right()
            } else {
                viewport.width
            };
            point(right, crate::toolbar::tui_height(window, cx))
        } else {
            // On the toolbar's bottom, its right edge on the island's (the
            // probe: 990-1272 in a 1280 window, the island ending at 1272).
            point(viewport.width - px(m.island_margin), px(m.toolbar_height))
        };
        // Configure Workspace... shows with a workspace open, as Fleet's:
        // a window with this menu always has one (the startup page has no
        // gear).
        let rows: [(&str, &str, &str, &str); 5] = [
            ("Settings", "open-settings", "expui/general/settings", "≡"),
            ("Keymap", "select-keymap", "weep/keyboard", "⌨"),
            ("Theme", "select-theme", "weep/theme", "●"),
            ("Plugins", "open-plugins", "expui/nodes/plugin", "◆"),
            (
                "Configure Workspace...",
                "weep/configure-workspace",
                "weep/configure-workspace",
                "□",
            ),
        ];
        let entries: Vec<MenuEntry> = rows
            .iter()
            .filter_map(|(label, id, path, glyph)| {
                let mut entry = MenuEntry::labelled(*label, id, cx)?;
                if let MenuEntry::Item(item) = &mut entry {
                    item.icon = Some(MenuIcon {
                        path: (*path).into(),
                        color: theme.icon_primary,
                        glyph,
                    });
                }
                Some(entry)
            })
            .collect();
        let focus = window.focused(cx);
        let menu = cx.new(|cx| {
            ContextMenu::new(entries, position, focus, cx)
                .anchored_right()
                .with_width(crate::theme::metrics::GEAR_MENU_WIDTH)
        });
        self.show_menu(menu, cx);
        self.menu_button = Some(crate::toolbar::Button::Settings);
    }

    /// `select-keymap`: Fleet's "Keymap" selector, the current preset first.
    pub(super) fn select_keymap(
        &mut self,
        _: &SelectKeymap,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let current = cx
            .global::<crate::settings::AppSettings>()
            .settings
            .keymap()
            .to_string();
        let mut entries: Vec<Entry> = crate::keymap::PRESETS
            .iter()
            .map(|(key, name)| {
                Entry::Choice(Choice {
                    key: key.to_string(),
                    name: name.to_string(),
                })
            })
            .collect();
        entries.push(Entry::Separator);
        entries.push(Entry::Action("Edit Keymap...".into()));
        let entries = crate::selector_popup::current_first(entries, &current);
        self.open_selector(
            Selects::Keymap,
            "Keymap",
            "Select keymap",
            entries,
            current,
            "No keymaps found",
            cx,
        );
    }

    /// `select-theme`: the "Theme" selector, previewing as it moves.
    pub(super) fn select_theme(&mut self, _: &SelectTheme, _: &mut Window, cx: &mut Context<Self>) {
        let current = cx
            .global::<crate::settings::AppSettings>()
            .settings
            .theme()
            .to_string();
        self.open_selector(
            Selects::Theme,
            "Theme",
            "Select color theme",
            theme_entries(),
            current,
            "No themes found",
            cx,
        );
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn open_selector(
        &mut self,
        selects: Selects,
        title: &str,
        placeholder: &str,
        entries: Vec<Entry>,
        current: String,
        empty: &str,
        cx: &mut Context<Self>,
    ) {
        let title = title.to_string();
        let placeholder = placeholder.to_string();
        let empty = empty.to_string();
        let first = current.clone();
        let popup =
            cx.new(|cx| SelectorPopup::new(title, placeholder, entries, Some(first), empty, cx));
        self.show_selector(popup, None, cx, move |this, event, cx| {
            let write = |key: &str, cx: &mut Context<Self>| {
                crate::settings::set_value(selects.key(), serde_json::json!(key), cx)
            };
            match event {
                SelectorEvent::Selected(key) => {
                    // Only the Theme selector previews (the probe).
                    if selects == Selects::Theme {
                        write(key, cx);
                    }
                }
                SelectorEvent::Choose(key) if selects == Selects::HttpEnvironment => {
                    this.http_environment_chosen(key, cx)
                }
                SelectorEvent::Choose(key) => write(key, cx),
                SelectorEvent::Action if selects == Selects::HttpEnvironment => {}
                SelectorEvent::Action => {
                    let window = this.window;
                    cx.defer(move |cx| {
                        let _ = window.update(cx, |_, window, cx| {
                            window.dispatch_action(Box::new(OpenKeymap), cx)
                        });
                    });
                }
                SelectorEvent::Cancel => {
                    if selects == Selects::Theme {
                        write(&current, cx);
                    }
                }
            }
        });
    }

    pub(super) fn show_selector(
        &mut self,
        popup: Entity<SelectorPopup>,
        restore: Option<FocusHandle>,
        cx: &mut Context<Self>,
        handle_event: impl Fn(&mut Self, &SelectorEvent, &mut Context<Self>) + 'static,
    ) {
        cx.subscribe(&popup, move |this, popup, event: &SelectorEvent, cx| {
            if this.selector.as_ref() != Some(&popup) {
                return;
            }
            handle_event(this, event, cx);
            if matches!(event, SelectorEvent::Selected(_)) {
                return;
            }
            this.selector = None;
            if let Some(handle) = &restore {
                this.focus_later(handle.clone(), cx);
            } else {
                this.focus_active_editor(cx);
            }
            cx.notify();
        })
        .detach();
        let handle = popup.read(cx).focus_handle(cx);
        self.selector = Some(popup);
        self.focus_later(handle, cx);
        cx.notify();
    }

    pub(super) fn selector_overlay(&self) -> Option<AnyElement> {
        self.selector.as_ref().map(|p| p.clone().into_any_element())
    }
}

/// The gear menu's actions on the workspace's root.
pub(in crate::workspace) fn actions(d: Div, cx: &Context<Workspace>) -> Div {
    d.on_action(cx.listener(Workspace::show_settings_menu))
        .on_action(cx.listener(Workspace::select_keymap))
        .on_action(cx.listener(Workspace::select_theme))
        .on_action(cx.listener(Workspace::open_keymap))
        .on_action(cx.listener(Workspace::configure_workspace))
        .on_action(cx.listener(Workspace::open_plugins))
        .on_action(cx.listener(Workspace::install_pack_prompt))
}

impl Workspace {
    pub(super) fn configure_workspace(
        &mut self,
        _: &ConfigureWorkspace,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.settings_tab(window, cx).update(cx, |view, cx| {
            view.set_scope(crate::settings_view::Scope::Workspace, cx);
            view.show_section("Toolchains", cx);
        });
    }
}

impl Workspace {
    /// `open-keymap`: the Keymap tab in the active split (one per
    /// workspace; an open one is activated), as `open-settings` does.
    pub(super) fn open_keymap(
        &mut self,
        _: &OpenKeymap,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self
            .focus_existing_tab(window, cx, |view| match view {
                TabView::Keymap(view) => Some(view),
                _ => None,
            })
            .is_some()
        {
            return;
        }
        let view = cx.new(crate::keymap_view::KeymapView::new);
        cx.subscribe(
            &view,
            |this, view, event: &KeymapViewEvent, cx| match event {
                KeymapViewEvent::RowMenu { id, at } => this.keymap_row_menu(view, id, *at, cx),
                KeymapViewEvent::EntryMenu { entry, at } => {
                    this.keymap_entry_menu(view, entry.clone(), *at, cx)
                }
                KeymapViewEvent::MoreActions { at } => this.keymap_more_actions(view, *at, cx),
                KeymapViewEvent::Edit {
                    id,
                    action,
                    replace,
                    when,
                } => this.open_shortcut_dialog(
                    view,
                    id,
                    action.clone(),
                    replace.clone(),
                    when.clone(),
                    cx,
                ),
                KeymapViewEvent::EditVimRc => this.edit_vim_rc(cx),
                KeymapViewEvent::EditHelixConfig => this.edit_helix_config(cx),
                KeymapViewEvent::SetWhen { entry, when } if !entry.is_vim() => {
                    let action = entry.spelt.trim_start_matches('-').to_string();
                    if let Some(chord) = entry.chord.clone() {
                        if edit_keymap_file(cx, |text| {
                            weep_keymap::user::set_when(
                                text,
                                &action,
                                &chord,
                                entry.when.as_deref(),
                                when.as_deref(),
                                weep_keymap::Platform::current(),
                            )
                        }) {
                            reveal_binding(view, action, chord, when.clone(), cx);
                        }
                    }
                }
                KeymapViewEvent::SetWhen { .. } => {}
            },
        )
        .detach();
        self.add_focused_tab(TabView::Keymap(view), window, cx);
    }
}

impl Workspace {
    /// The Keymap tab's "⋮" for action `id`, Fleet's rows: "Replace
    /// <chord> Shortcut..." for each chord, "Add Shortcut...", Reset
    /// Shortcuts (enabled while the user's file has entries for it), then a
    /// red "Remove <chord>" for each chord.
    fn keymap_row_menu(
        &mut self,
        view: Entity<KeymapView>,
        id: &'static str,
        at: crate::menu::Origin,
        cx: &mut Context<Self>,
    ) {
        let chords = view
            .read(cx)
            .row(id)
            .map(|r| r.chords.clone())
            .unwrap_or_default();
        let text = crate::settings::keymap_file().and_then(|p| std::fs::read_to_string(p).ok());
        let dangerous = cx.global::<Theme>().text_dangerous;
        let this = cx.weak_entity();
        let dialog = |replace: Option<String>| {
            let (this, view) = (this.clone(), view.clone());
            move |_: &mut Window, cx: &mut App| {
                let replace = replace.clone();
                let view = view.clone();
                // The chord's own entry: its spelling and condition.
                let (action, when) = match &replace {
                    Some(chord) => view.read(cx).binding_of(id, chord),
                    None => (id.to_string(), None),
                };
                let _ = this.update(cx, |w, cx| {
                    w.open_shortcut_dialog(view, id, action, replace, when, cx)
                });
            }
        };
        let mut entries = Vec::new();
        for chord in &chords {
            let label = format!("Replace {} Shortcut...", crate::keymap::presentable(chord));
            entries.push(MenuEntry::custom(label, dialog(Some(chord.clone()))));
        }
        entries.push(MenuEntry::custom("Add Shortcut...", dialog(None)));
        entries.push(MenuEntry::Separator);
        let mut reset = MenuEntry::custom("Reset Shortcuts", move |_, cx| {
            edit_keymap_file(cx, |text| weep_keymap::user::reset(text, id));
        });
        if !weep_keymap::user::touches(text.as_deref(), id) {
            if let MenuEntry::Item(item) = &mut reset {
                item.enabled = false;
            }
        }
        entries.push(reset);
        if !chords.is_empty() {
            entries.push(MenuEntry::Separator);
        }
        for chord in chords {
            let label = format!("Remove {}", crate::keymap::presentable(&chord));
            let (action, when) = view.read(cx).binding_of(id, &chord);
            let mut remove = MenuEntry::custom(label, move |_, cx| {
                edit_keymap_file(cx, |text| {
                    weep_keymap::user::remove(
                        text,
                        &action,
                        &chord,
                        when.as_deref(),
                        weep_keymap::Platform::current(),
                    )
                });
            });
            if let Some(extra) = remove.extra_mut() {
                extra.color = Some(dangerous);
            }
            entries.push(remove);
        }
        let focus = Some(view.read(cx).focus_handle(cx));
        self.open_menu(entries, at, focus, cx);
    }

    /// The table's "⋮" (or right click) on `entry`, its rows read from VS
    /// Code's and kept to Fleet's words where Fleet has the row: "Replace
    /// <chord> Shortcut...", "Add Shortcut..." (under the entry's
    /// `weep.when`), "Edit When..." (the When cell edited in
    /// place), "Show Same Shortcuts", "Copy Action ID", "Reset
    /// Shortcuts" (enabled while the user's file has entries for the
    /// action), then a red "Remove <chord>"; a removal entry's last row is
    /// "Restore <chord>", which gives the chord back. Every edit names the
    /// entry's own `weep.when`, so a conditioned binding is the one changed.
    fn keymap_entry_menu(
        &mut self,
        view: Entity<KeymapView>,
        entry: crate::keymap_view::Entry,
        at: crate::menu::Origin,
        cx: &mut Context<Self>,
    ) {
        if entry.is_vim() {
            return self.vim_entry_menu(view, entry, at, cx);
        }
        let id = entry.id;
        let action = entry.spelt.trim_start_matches('-').to_string();
        let text = crate::settings::keymap_file().and_then(|p| std::fs::read_to_string(p).ok());
        let dangerous = cx.global::<Theme>().text_dangerous;
        let platform = weep_keymap::Platform::current();
        let this = cx.weak_entity();
        let dialog = |replace: Option<String>| {
            let (this, view) = (this.clone(), view.clone());
            let (action, when) = (action.clone(), entry.when.clone());
            move |_: &mut Window, cx: &mut App| {
                let (replace, view) = (replace.clone(), view.clone());
                let (action, when) = (action.clone(), when.clone());
                let _ = this.update(cx, |w, cx| {
                    w.open_shortcut_dialog(view, id, action, replace, when, cx)
                });
            }
        };
        let bound = entry.chord.clone().filter(|_| !entry.removed);
        let mut entries = Vec::new();
        if let Some(chord) = &bound {
            let label = format!("Replace {} Shortcut...", crate::keymap::presentable(chord));
            entries.push(MenuEntry::custom(label, dialog(Some(chord.clone()))));
        }
        entries.push(MenuEntry::custom("Add Shortcut...", dialog(None)));
        if bound.is_some() {
            let (view, entry) = (view.clone(), entry.clone());
            entries.push(MenuEntry::custom("Edit When...", move |window, cx| {
                view.update(cx, |v, cx| v.edit_when(&entry, window, cx))
            }));
        }
        entries.push(MenuEntry::Separator);
        if let Some(chord) = entry.chord.clone() {
            let view = view.clone();
            entries.push(MenuEntry::custom(
                "Show Same Shortcuts",
                move |window, cx| view.update(cx, |v, cx| v.show_same(&chord, window, cx)),
            ));
        }
        {
            let action = action.clone();
            entries.push(MenuEntry::custom("Copy Action ID", move |_, cx| {
                cx.write_to_clipboard(gpui::ClipboardItem::new_string(action.clone()))
            }));
        }
        entries.push(MenuEntry::Separator);
        let mut reset = {
            let action = action.clone();
            MenuEntry::custom("Reset Shortcuts", move |_, cx| {
                edit_keymap_file(cx, |text| weep_keymap::user::reset(text, &action));
            })
        };
        if !weep_keymap::user::touches(text.as_deref(), &action) {
            if let MenuEntry::Item(item) = &mut reset {
                item.enabled = false;
            }
        }
        entries.push(reset);
        if let Some(chord) = entry.chord.clone() {
            entries.push(MenuEntry::Separator);
            let label = crate::keymap::presentable(&chord);
            let when = entry.when.clone();
            if entry.removed {
                entries.push(MenuEntry::custom(
                    format!("Restore {label}"),
                    move |_, cx| {
                        edit_keymap_file(cx, |text| {
                            weep_keymap::user::add(text, &action, &chord, when.as_deref(), platform)
                        });
                    },
                ));
            } else {
                let mut remove = MenuEntry::custom(format!("Remove {label}"), move |_, cx| {
                    edit_keymap_file(cx, |text| {
                        weep_keymap::user::remove(text, &action, &chord, when.as_deref(), platform)
                    });
                });
                if let Some(extra) = remove.extra_mut() {
                    extra.color = Some(dangerous);
                }
                entries.push(remove);
            }
        }
        let focus = Some(view.read(cx).focus_handle(cx));
        self.open_menu(entries, at, focus, cx);
    }

    /// The menu of a vim row of the table, which the keymap's edits never
    /// take: "Edit Vim RC File" (`weep/vim/edit-rc`; Helix mode's rows its
    /// config, `weep/helix/edit-config`), "Show Same
    /// Shortcuts" (its chord, or a mapping's keys in Vim's notation), and
    /// "Copy Action ID" for a mapping that runs an action.
    fn vim_entry_menu(
        &mut self,
        view: Entity<KeymapView>,
        entry: crate::keymap_view::Entry,
        at: crate::menu::Origin,
        cx: &mut Context<Self>,
    ) {
        let mut entries = Vec::new();
        entries.extend(MenuEntry::action(
            if entry.is_helix() {
                "weep/helix/edit-config"
            } else {
                "weep/vim/edit-rc"
            },
            cx,
        ));
        entries.push(MenuEntry::Separator);
        if let Some(chord) = entry.chord.clone() {
            let view = view.clone();
            entries.push(MenuEntry::custom(
                "Show Same Shortcuts",
                move |window, cx| view.update(cx, |v, cx| v.show_same(&chord, window, cx)),
            ));
        } else if let Some(keys) = entry.keys_text() {
            let view = view.clone();
            entries.push(MenuEntry::custom(
                "Show Same Shortcuts",
                move |window, cx| view.update(cx, |v, cx| v.show_same_keys(&keys, window, cx)),
            ));
        }
        if let Some(action) = entry.action_id() {
            entries.push(MenuEntry::custom("Copy Action ID", move |_, cx| {
                cx.write_to_clipboard(gpui::ClipboardItem::new_string(action.clone()))
            }));
        }
        let focus = Some(view.read(cx).focus_handle(cx));
        self.open_menu(entries, at, focus, cx);
    }

    /// The gear's "More Actions...": Restore All Defaults..., which asks
    /// first ("Restore Default Keymap") and empties the user's file's
    /// bindings, the `keymap` preset left as it is. Fleet's "Keyboard
    /// Shortcuts PDF" is its own document and has no WEEP counterpart.
    fn keymap_more_actions(
        &mut self,
        view: Entity<KeymapView>,
        at: Point<Pixels>,
        cx: &mut Context<Self>,
    ) {
        let this = cx.weak_entity();
        let entries = vec![MenuEntry::custom(
            "Restore All Defaults...",
            move |_, cx| {
                let _ = this.update(cx, |w, cx| {
                    w.confirm(
                        "Restore Default Keymap".into(),
                        Some("Every shortcut you changed goes back to the keymap's own.".into()),
                        vec![
                            DialogButton::dangerous("Restore"),
                            DialogButton::secondary("Cancel"),
                        ],
                        cx,
                        |_, ix, cx| {
                            if ix == 0 {
                                edit_keymap_file(cx, weep_keymap::user::restore_all);
                            }
                        },
                    )
                });
            },
        )];
        let focus = Some(view.read(cx).focus_handle(cx));
        self.open_menu(entries, at, focus, cx);
    }

    /// "Add Shortcut" or, with `replace`, "Replace Shortcut" for `id`: the
    /// dialog records a shortcut, Save writes it for `action` (the spelling
    /// the row's entry used) under `when` (the entry's `weep.when`).
    fn open_shortcut_dialog(
        &mut self,
        view: Entity<KeymapView>,
        id: &'static str,
        action: String,
        replace: Option<String>,
        when: Option<String>,
        cx: &mut Context<Self>,
    ) {
        let mut rows = view.read(cx).rows().to_vec();
        // The Ctrl chords vim takes in the editor, while it is on.
        rows.extend(view.read(cx).vim_conflict_rows());
        let replacing = replace.is_some();
        let dialog = cx.new(|cx| ShortcutDialog::new(replacing, id, rows, cx));
        cx.subscribe(&dialog, move |this, dialog, event: &ShortcutEvent, cx| {
            if this.shortcut_dialog.as_ref() != Some(&dialog) {
                return;
            }
            this.shortcut_dialog = None;
            if let ShortcutEvent::Save(chord) = event {
                let platform = weep_keymap::Platform::current();
                if edit_keymap_file(cx, |text| match &replace {
                    Some(old) => weep_keymap::user::replace(
                        text,
                        &action,
                        old,
                        chord,
                        when.as_deref(),
                        platform,
                    ),
                    None => weep_keymap::user::add(text, &action, chord, when.as_deref(), platform),
                }) {
                    reveal_binding(
                        view.clone(),
                        action.clone(),
                        chord.clone(),
                        when.clone(),
                        cx,
                    );
                }
            }
            let handle = view.read(cx).focus_handle(cx);
            this.focus_later(handle, cx);
            cx.notify();
        })
        .detach();
        let handle = dialog.read(cx).focus_handle(cx);
        self.shortcut_dialog = Some(dialog);
        self.focus_later(handle, cx);
        cx.notify();
    }

    pub(super) fn shortcut_dialog_overlay(&self) -> Option<AnyElement> {
        self.shortcut_dialog
            .as_ref()
            .map(|d| d.clone().into_any_element())
    }
}

fn reveal_binding(
    view: Entity<KeymapView>,
    action: String,
    chord: String,
    when: Option<String>,
    cx: &mut App,
) {
    cx.defer(move |cx| {
        view.update(cx, |view, cx| {
            view.select_binding(&action, &chord, when.as_deref(), cx);
        });
    });
}

fn edit_keymap_file(
    cx: &mut App,
    edit: impl FnOnce(Option<&str>) -> anyhow::Result<String>,
) -> bool {
    let Some(path) = crate::settings::keymap_file() else {
        return false;
    };
    let file = weep_folder::FilePaths::alone(path);
    if let Err(e) = write_keymap(&file, edit) {
        crate::workspace::notify_settings_error(
            format!("keymap.json: {e:#}\n{}", file.write.display()),
            cx,
        );
        return false;
    }
    crate::keymap::reload(cx);
    true
}

fn write_keymap(
    file: &weep_folder::FilePaths,
    edit: impl FnOnce(Option<&str>) -> anyhow::Result<String>,
) -> anyhow::Result<()> {
    let text = file.read_to_string()?;
    let out = edit(text.as_deref())?;
    file.write(&out)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keymap_edits_create_a_missing_file_but_leave_an_unreadable_one_alone() {
        let dir = tempfile::tempdir().unwrap();
        let file = weep_folder::FilePaths::alone(dir.path().join("config/keymap.json"));
        let add = |text: Option<&str>| {
            weep_keymap::user::add(
                text,
                "copy",
                "ctrl-insert",
                None,
                weep_keymap::Platform::current(),
            )
        };
        write_keymap(&file, add).unwrap();
        assert_eq!(file.read_to_string().unwrap(), Some(add(None).unwrap()));
        for original in [b"\xff\xfe{\0}\0".as_slice(), br#"{"keymap": [bad"#] {
            std::fs::write(&file.write, original).unwrap();
            assert!(write_keymap(&file, add).is_err());
            assert_eq!(std::fs::read(&file.write).unwrap(), original);
        }
    }
}
