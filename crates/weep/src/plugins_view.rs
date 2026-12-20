//! Fleet's Plugins tab (`open-plugins`; the Settings tool's "Plugins"
//! link, the gear's Plugins row, File › Settings › Plugins...), its
//! installed half only (`docs/fleet-probe.md`, "The Plugins tab"): a list
//! column with a search field and the packs under "Bundled" and
//! "Installed" headers ("Results" while searching), each row the pack's
//! picture, its name over its version and id, a check box that turns it on
//! or off and the "..." menu; the selected pack's detail beside it, with
//! Remove for a user's pack, the switch as a button, what it gives, what it
//! asks for and why it failed. Fleet's marketplace half is not built.
//!
//! A switch writes `weep.packs.enabled` or `weep.packs.disabled` into the
//! user's own settings file (`settings::set_value`), never a workspace's,
//! and takes effect at once (`pack_live.rs`); turning a user's pack on
//! records what it asks for as granted (`weep_pack::granted`). Fleet's Mark
//! as Required for Workspace writes the pack's id into the workspace's
//! `.weep/settings.json` `weep.packs.recommended` (Unmark takes it out),
//! which enables nothing. The rows are `rows.rs`'s plain data; the
//! workspace hosts the menus, the Remove dialog and the install prompt
//! (`workspace/plugins.rs`).

mod rows;

pub use rows::{AtStart, PackRow};

use crate::actions::{PopupConfirm, PopupDown, PopupPageDown, PopupPageUp, PopupUp};
use crate::assets::icon;
use crate::input::{InputEvent, TextInput};
use crate::search_tool::frame;
use crate::settings::AppSettings;
use crate::skin::{Cell, Skin};
use crate::theme::{Metrics, Theme};
use gpui::{
    div, prelude::*, px, AnyElement, App, Context, ElementId, Entity, EventEmitter, FocusHandle,
    Focusable, FontWeight, Pixels, Point, Render, ScrollHandle, SharedString, Subscription, Window,
};
use std::sync::RwLock;
use weep_pack::Selection;

/// The key context of the tab: its arrows, pages and Enter.
pub const CONTEXT: &str = "PluginsTool";

/// The tui skin's list column, in cells (estimate).
const TUI_LIST_COLS: usize = 30;

static AT_START: RwLock<Option<AtStart>> = RwLock::new(None);

/// Kept by `main` once the table is made, and again each time the packs
/// are loaded while WEEP runs (`pack_live.rs`).
pub fn set_at_start(at: AtStart) {
    *AT_START.write().unwrap_or_else(|e| e.into_inner()) = Some(at);
}

/// What the packs are as the table was last made (nothing refused when
/// `main` set none).
pub fn at_start() -> AtStart {
    AT_START
        .read()
        .unwrap_or_else(|e| e.into_inner())
        .clone()
        .unwrap_or_default()
}

pub use rows::{mark_said, recommended_words, refusal_words, required_after, said_key};

#[derive(Clone, Debug, PartialEq)]
pub enum PluginsViewEvent {
    /// The "..." of pack `id`'s row (or a right click on it), at `at`.
    RowMenu { id: String, at: Point<Pixels> },
    /// The gear beside the field, at `at`.
    More { at: Point<Pixels> },
    /// Remove pack `id` (asks first).
    Remove { id: String },
    /// A pack was switched; the change is made at once.
    Switched { name: String, on: bool },
    /// Mark as Required for Workspace (`required`), or Unmark.
    Required { id: String, required: bool },
}

pub struct PluginsView {
    rows: Vec<PackRow>,
    /// The rows the query leaves, by index into `rows`.
    shown: Vec<usize>,
    /// The selected one among `shown`, and the one under the pointer.
    selected: usize,
    hovered: Option<usize>,
    search: Entity<TextInput>,
    scroll: ScrollHandle,
    detail_scroll: ScrollHandle,
    /// The workspace the tab is in: its `weep.packs.recommended`.
    root: Option<std::path::PathBuf>,
    required: Vec<String>,
    _settings: Subscription,
}

impl EventEmitter<PluginsViewEvent> for PluginsView {}

impl Focusable for PluginsView {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.search.read(cx).focus_handle(cx)
    }
}

/// The user's own selection, as the settings say now.
pub fn selection_now(cx: &App) -> Selection {
    cx.try_global::<AppSettings>()
        .map(|a| Selection::from_user(&a.settings))
        .unwrap_or_default()
}

/// The page's rows now.
pub fn current_rows(cx: &App) -> Vec<PackRow> {
    let dir = weep_pack::user_packs_dir();
    rows::rows(&selection_now(cx), &at_start(), dir.as_deref())
}

/// Pack `id` switched `on` or off in the user's own settings file. A
/// user's pack turned on is granted what its manifest asks for now (the
/// page showed it): a later version that asks for more stays off until
/// turned on again.
pub fn switch(id: &str, bundled: bool, on: bool, cx: &mut App) {
    if on && !bundled {
        grant(id);
    }
    let now = selection_now(cx);
    let next = now.switched(id, bundled, on);
    if next == now {
        return;
    }
    if bundled {
        crate::settings::set_value("weep.packs.disabled", serde_json::json!(next.disabled), cx);
    } else {
        crate::settings::set_value("weep.packs.enabled", serde_json::json!(next.enabled), cx);
    }
}

/// Records what user pack `id` asks for now as granted.
fn grant(id: &str) {
    let (Some(dir), Some(file)) = (weep_pack::user_packs_dir(), weep_pack::Granted::file()) else {
        return;
    };
    if !weep_pack::valid_id(id) {
        return;
    }
    let Ok(text) = std::fs::read_to_string(dir.join(id).join(weep_pack::layout::MANIFEST)) else {
        return;
    };
    let Ok(manifest) = weep_pack::Manifest::parse(&text) else {
        return;
    };
    if let Err(e) = weep_pack::granted::grant_now(&file, id, &manifest.capabilities) {
        eprintln!("weep: {}: {e}", file.display());
    }
}

/// The packs the workspace on `root` marks as required
/// (`weep.packs.recommended` in its own settings file).
pub fn required_in(root: &std::path::Path, cx: &App) -> Vec<String> {
    match crate::settings::workspace_value(cx, root, "weep.packs.recommended") {
        Some(serde_json::Value::Array(items)) => items
            .iter()
            .filter_map(|v| v.as_str().map(str::to_string))
            .collect(),
        _ => Vec::new(),
    }
}

impl PluginsView {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let search = cx.new(|cx| TextInput::new("Search plugins", cx));
        cx.subscribe(&search, Self::on_input).detach();
        let settings = cx.observe_global::<AppSettings>(|this, cx| this.refresh(cx));
        let mut view = PluginsView {
            rows: current_rows(cx),
            shown: Vec::new(),
            selected: 0,
            hovered: None,
            search,
            scroll: ScrollHandle::new(),
            detail_scroll: ScrollHandle::new(),
            root: None,
            required: Vec::new(),
            _settings: settings,
        };
        view.refilter(cx);
        view
    }

    /// The workspace the tab is in, whose required packs it shows.
    pub fn set_root(&mut self, root: std::path::PathBuf, cx: &mut Context<Self>) {
        self.required = required_in(&root, cx);
        self.root = Some(root);
        cx.notify();
    }

    /// Whether the workspace marks pack `id` as required.
    pub fn is_required(&self, id: &str) -> bool {
        self.required.iter().any(|r| r == id)
    }

    /// The rows read again (a switch, an install, a removal), the selected
    /// pack kept.
    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        let id = self.selected_row().map(|r| r.id.clone());
        self.rows = current_rows(cx);
        if let Some(root) = &self.root {
            self.required = required_in(root, cx);
        }
        self.refilter(cx);
        if let Some(id) = id {
            self.select_id(&id, cx);
        }
    }

    /// Selects pack `id` if it is shown.
    pub fn select_id(&mut self, id: &str, cx: &mut Context<Self>) {
        if let Some(ix) = self.shown.iter().position(|&i| self.rows[i].id == id) {
            self.selected = ix;
            self.scroll.scroll_to_item(ix);
            cx.notify();
        }
    }

    pub fn selected_row(&self) -> Option<&PackRow> {
        self.shown.get(self.selected).map(|&i| &self.rows[i])
    }

    pub fn row(&self, id: &str) -> Option<&PackRow> {
        self.rows.iter().find(|r| r.id == id)
    }

    fn on_input(&mut self, _: Entity<TextInput>, event: &InputEvent, cx: &mut Context<Self>) {
        match event {
            InputEvent::Changed => {
                self.selected = 0;
                self.refilter(cx);
            }
            InputEvent::Submit { .. } => self.toggle_selected(cx),
            _ => {}
        }
    }

    fn refilter(&mut self, cx: &mut Context<Self>) {
        let query = self.search.read(cx).text().to_string();
        let found = rows::filter(&self.rows, &query);
        // Bundled first, then the user's, as the headers have them.
        let (mut bundled, user): (Vec<usize>, Vec<usize>) =
            found.into_iter().partition(|&i| self.rows[i].bundled);
        bundled.extend(user);
        self.shown = bundled;
        self.selected = self.selected.min(self.shown.len().saturating_sub(1));
        self.hovered = None;
        cx.notify();
    }

    fn searching(&self, cx: &App) -> bool {
        !self.search.read(cx).text().trim().is_empty()
    }

    fn step(&mut self, delta: isize, cx: &mut Context<Self>) {
        let len = self.shown.len() as isize;
        if len > 0 {
            self.selected = (self.selected as isize + delta).clamp(0, len - 1) as usize;
            self.scroll.scroll_to_item(self.item_of(self.selected, cx));
            cx.notify();
        }
    }

    /// The list's child of shown row `ix`: headers come before rows.
    fn item_of(&self, ix: usize, cx: &App) -> usize {
        if self.searching(cx) {
            return ix + 1;
        }
        let bundled = self.shown.iter().filter(|&&i| self.rows[i].bundled).count();
        if ix < bundled {
            ix + 1
        } else {
            ix + 2
        }
    }

    fn up(&mut self, _: &PopupUp, _: &mut Window, cx: &mut Context<Self>) {
        self.step(-1, cx);
    }

    fn down(&mut self, _: &PopupDown, _: &mut Window, cx: &mut Context<Self>) {
        self.step(1, cx);
    }

    fn page_up(&mut self, _: &PopupPageUp, _: &mut Window, cx: &mut Context<Self>) {
        self.step(-10, cx);
    }

    fn page_down(&mut self, _: &PopupPageDown, _: &mut Window, cx: &mut Context<Self>) {
        self.step(10, cx);
    }

    fn confirm(&mut self, _: &PopupConfirm, _: &mut Window, cx: &mut Context<Self>) {
        self.toggle_selected(cx);
    }

    fn toggle_selected(&mut self, cx: &mut Context<Self>) {
        if let Some(&i) = self.shown.get(self.selected) {
            self.toggle(i, cx);
        }
    }

    /// Row `i` (into `rows`) switched.
    fn toggle(&mut self, i: usize, cx: &mut Context<Self>) {
        let row = &self.rows[i];
        let (id, bundled, on, name) = (row.id.clone(), row.bundled, !row.on, row.name.clone());
        switch(&id, bundled, on, cx);
        self.refresh(cx);
        cx.emit(PluginsViewEvent::Switched { name, on });
    }

    fn select(&mut self, ix: usize, cx: &mut Context<Self>) {
        if self.selected != ix {
            self.selected = ix;
            self.detail_scroll.set_offset(gpui::point(px(0.), px(0.)));
            cx.notify();
        }
    }

    fn hover(&mut self, ix: Option<usize>, cx: &mut Context<Self>) {
        if self.hovered != ix {
            self.hovered = ix;
            cx.notify();
        }
    }

    /// A header line: "Bundled 2", its count in secondary text.
    fn header(
        label: &str,
        count: usize,
        tui: bool,
        theme: &Theme,
        m: &Metrics,
        cell: Cell,
    ) -> AnyElement {
        div()
            .flex_shrink_0()
            .h(px(if tui { cell.h } else { m.plugins_header_height }))
            .when(!tui, |d| d.px(px(m.plugins_header_pad_x)))
            .flex()
            .items_center()
            .gap(px(if tui { cell.w } else { m.plugins_count_gap }))
            .whitespace_nowrap()
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme.text_primary)
                    .child(SharedString::from(label.to_string())),
            )
            .child(
                div()
                    .text_color(theme.text_secondary)
                    .child(SharedString::from(count.to_string())),
            )
            .into_any_element()
    }

    fn render_row(
        &self,
        ix: usize,
        focused: bool,
        theme: &Theme,
        m: &Metrics,
        cx: &Context<Self>,
    ) -> AnyElement {
        let i = self.shown[ix];
        let row = &self.rows[i];
        let tui = Skin::current(cx) == Skin::Tui;
        let cell = Cell::current(cx);
        let selected = ix == self.selected;
        let lit = self.hovered == Some(ix);
        let failed = !row.problems.is_empty() && (row.on || row.loaded);
        let id = row.id.clone();
        let (press, menu, hover, check, more) = (
            cx.entity(),
            cx.entity(),
            cx.entity(),
            cx.entity(),
            cx.entity(),
        );
        let wash_bg = if selected && focused {
            Some(theme.list_bg_focused)
        } else if selected {
            Some(theme.list_bg_selected)
        } else if lit {
            Some(theme.list_bg_hovered)
        } else {
            None
        };
        let name_color = if selected && focused {
            theme.list_text_focused
        } else {
            theme.text_primary
        };
        let menu_id = id.clone();
        let more_id = id.clone();
        let check_box = div()
            .id(ElementId::NamedInteger("plugins-check".into(), ix as u64))
            .flex_shrink_0()
            .cursor_pointer()
            .on_click(move |_, _, cx| {
                check.update(cx, |this, cx| {
                    this.select(ix, cx);
                    this.toggle(i, cx);
                })
            })
            .child(if tui {
                div()
                    .child(crate::skin::checkbox(row.on))
                    .into_any_element()
            } else {
                crate::dialog::check_box(row.on, theme, m).into_any_element()
            });
        let more_button = div()
            .id(ElementId::NamedInteger("plugins-more".into(), ix as u64))
            .flex_shrink_0()
            .size(px(if tui { cell.h } else { m.keymap_button }))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(m.popup_row_radius))
            .cursor_pointer()
            .hover(|s| s.bg(theme.list_bg_hovered))
            .tooltip(crate::tooltip::Tooltip::text("More Actions..."))
            .on_click(move |e, _, cx| {
                let at = e.position();
                let id = more_id.clone();
                more.update(cx, |this, cx| {
                    this.select(ix, cx);
                    cx.emit(PluginsViewEvent::RowMenu { id, at });
                })
            })
            .child(if tui {
                div().child("⋯").into_any_element()
            } else {
                icon(
                    "expui/general/moreHorizontal",
                    m.icon_size,
                    theme.icon_primary,
                )
                .into_any_element()
            });
        let sub = SharedString::from(rows::subtitle(row));
        let sub_color = if failed {
            theme.text_dangerous
        } else {
            theme.text_secondary
        };
        let wash = div()
            .id(ElementId::NamedInteger("plugins-row".into(), ix as u64))
            .w_full()
            .flex()
            .items_center()
            .whitespace_nowrap()
            .overflow_hidden()
            .when_some(wash_bg, |d, bg| d.bg(bg))
            .on_mouse_down(gpui::MouseButton::Left, move |_, _, cx| {
                press.update(cx, |this, cx| this.select(ix, cx))
            })
            .on_mouse_down(gpui::MouseButton::Right, move |e, _, cx| {
                let at = e.position;
                let id = menu_id.clone();
                menu.update(cx, |this, cx| {
                    this.select(ix, cx);
                    cx.emit(PluginsViewEvent::RowMenu { id, at });
                })
            });
        let wash = if tui {
            // One row: `[x] Name  0.1.0 · id`, the "⋯" at the end.
            wash.h(px(cell.h))
                .gap(px(cell.w))
                .child(check_box)
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .overflow_hidden()
                        .flex()
                        .gap(px(cell.w))
                        .child(
                            div()
                                .flex_shrink_0()
                                .text_color(name_color)
                                .child(SharedString::from(row.name.clone())),
                        )
                        .child(div().text_color(sub_color).child(sub)),
                )
                .when(lit || selected, |d| d.child(more_button))
        } else {
            wash.h(px(m.plugins_row_wash))
                .rounded(px(m.plugins_row_radius))
                .pl(px(m.plugins_icon_x))
                .pr(px(m.plugins_more_right))
                .child(
                    div()
                        .size(px(m.plugins_icon))
                        .flex_shrink_0()
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(icon(
                            "expui/nodes/pluginLogo",
                            m.plugins_icon,
                            if failed {
                                theme.text_dangerous
                            } else {
                                theme.icon_primary
                            },
                        )),
                )
                .child(
                    div()
                        .ml(px(m.plugins_text_gap))
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .h(px(m.plugins_name_line))
                                .flex()
                                .items_center()
                                .text_color(name_color)
                                .child(crate::label::fitted(SharedString::from(row.name.clone()))),
                        )
                        .child(
                            div()
                                .h(px(m.plugins_sub_line))
                                .flex()
                                .items_center()
                                .text_size(px(m.plugins_sub_size))
                                .text_color(if selected && focused && !failed {
                                    theme.list_text_focused
                                } else {
                                    sub_color
                                })
                                .child(crate::label::fitted(sub)),
                        ),
                )
                .child(check_box)
                .child(div().w(px(m.plugins_check_gap)).flex_shrink_0())
                .child(more_button)
        };
        div()
            .id(ElementId::NamedInteger("plugins-line".into(), ix as u64))
            .flex_shrink_0()
            .w_full()
            .h(px(if tui { cell.h } else { m.plugins_row_height }))
            .when(!tui, |d| d.px(px(m.plugins_row_inset)))
            .flex()
            .items_center()
            .on_hover(move |on, _, cx| {
                let on = *on;
                hover.update(cx, |this, cx| {
                    if on {
                        this.hover(Some(ix), cx)
                    } else if this.hovered == Some(ix) {
                        this.hover(None, cx)
                    }
                })
            })
            .child(wash)
            .into_any_element()
    }

    fn render_list(
        &self,
        focused: bool,
        theme: &Theme,
        m: &Metrics,
        cx: &Context<Self>,
    ) -> AnyElement {
        let tui = Skin::current(cx) == Skin::Tui;
        let cell = Cell::current(cx);
        let mut list = div()
            .id("plugins-list")
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .overflow_y_scroll()
            .track_scroll(&self.scroll);
        if self.searching(cx) {
            list = list.child(Self::header(
                "Results",
                self.shown.len(),
                tui,
                theme,
                m,
                cell,
            ));
            for ix in 0..self.shown.len() {
                list = list.child(self.render_row(ix, focused, theme, m, cx));
            }
            if self.shown.is_empty() {
                list = list.child(
                    div()
                        .when(!tui, |d| d.px(px(m.plugins_header_pad_x)))
                        .text_color(theme.text_secondary)
                        .child("Nothing found"),
                );
            }
        } else {
            let bundled = self.shown.iter().filter(|&&i| self.rows[i].bundled).count();
            let user = self.shown.len() - bundled;
            list = list.child(Self::header("Bundled", bundled, tui, theme, m, cell));
            for ix in 0..bundled {
                list = list.child(self.render_row(ix, focused, theme, m, cx));
            }
            list = list.child(Self::header("Installed", user, tui, theme, m, cell));
            for ix in bundled..self.shown.len() {
                list = list.child(self.render_row(ix, focused, theme, m, cx));
            }
            if user == 0 {
                list = list.child(
                    div()
                        .id("plugins-install-link")
                        .when(!tui, |d| d.px(px(m.plugins_header_pad_x)))
                        .text_color(theme.link)
                        .cursor_pointer()
                        .on_click(|_, window, cx| {
                            window.dispatch_action(Box::new(crate::actions::InstallPack), cx)
                        })
                        .child("Install from Disk..."),
                );
            }
        }
        let hover_out = cx.entity();
        div()
            .id("plugins-list-area")
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .on_hover(move |on, _, cx| {
                if !*on {
                    hover_out.update(cx, |this, cx| this.hover(None, cx))
                }
            })
            .child(list)
            .into_any_element()
    }

    /// A titled block of lines in the detail.
    fn section(
        title: &str,
        lines: Vec<(String, bool)>,
        tui: bool,
        theme: &Theme,
        m: &Metrics,
        cell: Cell,
    ) -> AnyElement {
        let line_h = if tui { cell.h } else { m.plugins_text_line };
        let mut d = div()
            .mt(px(if tui { cell.h } else { m.plugins_section_gap }))
            .flex()
            .flex_col()
            .child(
                div()
                    .min_h(px(line_h))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme.text_primary)
                    .child(SharedString::from(title.to_string())),
            );
        for (text, warn) in lines {
            d = d.child(
                div()
                    .min_h(px(line_h))
                    .text_color(if warn {
                        theme.text_dangerous
                    } else {
                        theme.text_primary
                    })
                    .child(SharedString::from(text)),
            );
        }
        d.into_any_element()
    }

    fn render_detail(&self, theme: &Theme, m: &Metrics, cx: &Context<Self>) -> AnyElement {
        let tui = Skin::current(cx) == Skin::Tui;
        let cell = Cell::current(cx);
        let Some(row) = self.selected_row() else {
            return div().into_any_element();
        };
        let failed = !row.problems.is_empty() && (row.on || row.loaded);
        let id = row.id.clone();
        let switch_label = if row.on { "Disable" } else { "Enable" };
        let switch_entity = cx.entity();
        let i = self.shown[self.selected];
        let remove_entity = cx.entity();
        let remove_id = id.clone();
        let mut buttons =
            div()
                .flex()
                .flex_shrink_0()
                .gap(px(if tui { cell.w } else { m.plugins_button_gap }));
        // Fleet's Remove comes first, primary; a bundled pack has none.
        if !row.bundled {
            let remove = move |_: &gpui::ClickEvent, _: &mut Window, cx: &mut App| {
                let id = remove_id.clone();
                remove_entity.update(cx, |_, cx| cx.emit(PluginsViewEvent::Remove { id }))
            };
            buttons = buttons.child(if tui {
                crate::skin::button("plugins-remove", "Remove", true, theme, cell)
                    .on_click(remove)
                    .into_any_element()
            } else {
                crate::dialog::button(
                    "plugins-remove",
                    "Remove".into(),
                    crate::dialog::ButtonKind::Primary,
                    false,
                    theme,
                    m,
                )
                .on_click(remove)
                .into_any_element()
            });
        }
        let toggle = move |_: &gpui::ClickEvent, _: &mut Window, cx: &mut App| {
            switch_entity.update(cx, |this, cx| this.toggle(i, cx))
        };
        let lone = row.bundled;
        buttons = buttons.child(if tui {
            crate::skin::button("plugins-switch", switch_label, lone, theme, cell)
                .on_click(toggle)
                .into_any_element()
        } else {
            crate::dialog::button(
                "plugins-switch",
                switch_label.into(),
                if lone {
                    crate::dialog::ButtonKind::Primary
                } else {
                    crate::dialog::ButtonKind::Secondary
                },
                false,
                theme,
                m,
            )
            .on_click(toggle)
            .into_any_element()
        });
        if self.root.is_some() {
            let required = self.is_required(&id);
            let label = if required {
                "Unmark as Required for Workspace"
            } else {
                "Mark as Required for Workspace"
            };
            let mark_entity = cx.entity();
            let mark_id = id.clone();
            let mark = move |_: &gpui::ClickEvent, _: &mut Window, cx: &mut App| {
                let id = mark_id.clone();
                mark_entity.update(cx, |_, cx| {
                    cx.emit(PluginsViewEvent::Required {
                        id,
                        required: !required,
                    })
                })
            };
            buttons = buttons.child(if tui {
                crate::skin::button("plugins-required", label, false, theme, cell)
                    .on_click(mark)
                    .into_any_element()
            } else {
                crate::dialog::button(
                    "plugins-required",
                    label.into(),
                    crate::dialog::ButtonKind::Secondary,
                    false,
                    theme,
                    m,
                )
                .on_click(mark)
                .into_any_element()
            });
        }
        let sub = match (row.version.is_empty(), row.bundled) {
            (true, _) => row.id.clone(),
            (false, true) => format!("{} · {} · bundled", row.version, row.id),
            (false, false) => format!("{} · {}", row.version, row.id),
        };
        let head = if tui {
            div()
                .flex()
                .flex_col()
                .child(
                    div()
                        .font_weight(FontWeight::BOLD)
                        .child(SharedString::from(row.name.clone())),
                )
                .child(
                    div()
                        .text_color(theme.text_secondary)
                        .child(SharedString::from(sub)),
                )
                .into_any_element()
        } else {
            div()
                .h(px(m.plugins_detail_head))
                .flex_shrink_0()
                .flex()
                .child(
                    div()
                        .size(px(m.plugins_detail_head))
                        .flex_shrink_0()
                        .flex()
                        .items_center()
                        .child(icon(
                            "expui/nodes/pluginLogo",
                            m.plugins_detail_icon,
                            if failed {
                                theme.text_dangerous
                            } else {
                                theme.icon_primary
                            },
                        )),
                )
                .child(
                    div()
                        .ml(px(m.plugins_detail_icon_gap
                            - (m.plugins_detail_head - m.plugins_detail_icon)))
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .h(px(m.plugins_title_line))
                                .flex()
                                .items_center()
                                .text_size(px(m.plugins_title_size))
                                .child(crate::label::fitted(SharedString::from(row.name.clone()))),
                        )
                        .child(
                            div()
                                .mt(px(m.plugins_sub_top))
                                .text_color(theme.text_secondary)
                                .child(crate::label::fitted(SharedString::from(sub))),
                        ),
                )
                .into_any_element()
        };
        let line_h = if tui { cell.h } else { m.plugins_text_line };
        let gap = |fleet: f32| px(if tui { cell.h } else { fleet });
        let mut body = div()
            .id("plugins-detail")
            .flex_1()
            .min_w_0()
            .h_full()
            .overflow_y_scroll()
            .track_scroll(&self.detail_scroll)
            .flex()
            .flex_col()
            .when(!tui, |d| {
                d.pt(px(m.plugins_field_top))
                    .px(px(m.plugins_detail_pad_x))
                    .pb(px(m.plugins_detail_pad_x))
            })
            .when(tui, |d| d.px(px(cell.w)))
            .child(head)
            .child(div().mt(gap(m.plugins_buttons_top)).child(buttons));
        if self.is_required(&row.id) {
            body = body.child(
                div()
                    .mt(gap(m.plugins_text_top))
                    .min_h(px(line_h))
                    .text_color(theme.text_secondary)
                    .child("Required for this workspace"),
            );
        }
        if let Some(text) = &row.description {
            body = body.child(
                div()
                    .mt(gap(m.plugins_text_top))
                    .min_h(px(line_h))
                    .child(SharedString::from(text.clone())),
            );
        }
        if !row.problems.is_empty() {
            let title = if failed {
                "Not loaded"
            } else {
                "Would not load"
            };
            let lines = row.problems.iter().map(|p| (p.clone(), true)).collect();
            body = body.child(Self::section(title, lines, tui, theme, m, cell));
        }
        let gives = if row.gives.is_empty() {
            vec![("Nothing WEEP reads yet".to_string(), false)]
        } else {
            row.gives.iter().map(|g| (g.clone(), false)).collect()
        };
        body = body.child(Self::section("Gives", gives, tui, theme, m, cell));
        let asks = row.asks.iter().map(|a| (a.words.clone(), a.warn)).collect();
        body = body.child(Self::section("Asks for", asks, tui, theme, m, cell));
        if let Some(folder) = &row.folder {
            body = body.child(Self::section(
                "Folder",
                vec![(folder.display().to_string(), false)],
                tui,
                theme,
                m,
                cell,
            ));
        }
        body.into_any_element()
    }

    /// The tui skin's frame: the rule under the field's row and the one
    /// between the list and the detail (`docs/tui-skin.md`, "Plugins").
    pub fn tui_edges() -> crate::skin::Edges {
        crate::skin::Edges {
            rules_from_top: vec![2],
            vrules: vec![(TUI_LIST_COLS + 1, 2)],
            ..Default::default()
        }
    }
}

impl Render for PluginsView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.global::<Theme>().clone();
        let m = *cx.global::<Metrics>();
        let tui = Skin::current(cx) == Skin::Tui;
        let cell = Cell::current(cx);
        let focused = self.search.read(cx).is_focused(window);
        let gear = cx.entity();
        let gear_button = div()
            .id("plugins-gear")
            .size(px(if tui { cell.h } else { m.keymap_button }))
            .flex_shrink_0()
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(m.popup_row_radius))
            .cursor_pointer()
            .hover(|s| s.bg(theme.list_bg_hovered))
            .tooltip(crate::tooltip::Tooltip::text("More Actions..."))
            .on_click(move |e, _, cx| {
                let at = e.position();
                gear.update(cx, |_, cx| cx.emit(PluginsViewEvent::More { at }))
            })
            .child(if tui {
                div()
                    .text_color(theme.text_secondary)
                    .child("≡")
                    .into_any_element()
            } else {
                icon("expui/general/settings", m.icon_size, theme.icon_primary).into_any_element()
            });
        let root = div()
            .key_context(CONTEXT)
            .on_action(cx.listener(Self::up))
            .on_action(cx.listener(Self::down))
            .on_action(cx.listener(Self::page_up))
            .on_action(cx.listener(Self::page_down))
            .on_action(cx.listener(Self::confirm))
            .size_full()
            .text_color(theme.text_primary);
        if tui {
            // Row 0: the field across the whole width and the gear; a rule
            // under it; then the list, a rule, the detail.
            let field = div()
                .h(px(cell.h))
                .flex()
                .items_center()
                .gap(px(cell.w))
                .child(div().flex_1().min_w_0().h_full().child(self.search.clone()))
                .child(gear_button);
            return root
                .flex()
                .flex_col()
                .font_family(theme.mono_font.clone())
                .text_size(px(cell.font_size))
                .line_height(px(cell.h))
                .child(field)
                .child(div().h(px(cell.h)).flex_shrink_0())
                .child(
                    div()
                        .flex_1()
                        .min_h_0()
                        .flex()
                        .child(
                            div()
                                .w(cell.cols(TUI_LIST_COLS))
                                .flex_shrink_0()
                                .h_full()
                                .flex()
                                .flex_col()
                                .child(self.render_list(focused, &theme, &m, cx)),
                        )
                        .child(div().w(cell.cols(1)).flex_shrink_0())
                        .child(self.render_detail(&theme, &m, cx)),
                )
                .into_any_element();
        }
        let field = frame(focused, window, &theme, &m)
            .h(px(m.keymap_field_height))
            .pl(px(m.settings_control_pad_x))
            .gap(px(m.popup_row_icon_gap))
            .when(focused && self.shown.is_empty(), |d| {
                d.border_color(theme.text_dangerous)
            })
            .child(icon(
                "expui/general/search",
                m.icon_size,
                theme.icon_secondary,
            ))
            .child(div().flex_1().min_w_0().h_full().child(self.search.clone()));
        root.flex()
            .font_family(theme.ui_font.clone())
            .text_size(px(m.ui_font_size))
            .child(
                div()
                    .w(px(m.plugins_list_width))
                    .flex_shrink_0()
                    .h_full()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .mt(px(m.plugins_field_top))
                            .pl(px(m.plugins_field_pad_left))
                            .pr(px(m.plugins_field_pad_right))
                            .flex_shrink_0()
                            .flex()
                            .items_center()
                            .gap(px(m.plugins_count_gap))
                            .child(field)
                            .child(gear_button),
                    )
                    .child(div().h(px(m.plugins_header_top)).flex_shrink_0())
                    .child(self.render_list(focused, &theme, &m, cx)),
            )
            .child(
                div()
                    .w(px(m.plugins_separator))
                    .h_full()
                    .flex_shrink_0()
                    .bg(theme.background_primary),
            )
            .child(self.render_detail(&theme, &m, cx))
            .into_any_element()
    }
}
