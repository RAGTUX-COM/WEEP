//! Fleet's Keymap tab (`open-keymap`; the Keymap selector's "Edit
//! Keymap..."), as the probe saw it (`docs/fleet-probe.md`, "Settings menu
//! and Keymap"): a fixed column centred in the editor island holding the
//! "Search actions" field, with its keyboard button ("Search by Shortcut")
//! that makes it record a shortcut and list the actions bound to it, the
//! gear beside it ("More Actions...": Restore All Defaults...), and a row
//! per action WEEP answers to, the bound ones first: its title on the left
//! and its chords on the right joined by "or". The selected and the hovered
//! row draw each chord in a box and show the "⋮" beside them, whose menu
//! replaces, adds, resets and removes the action's shortcuts in the user's
//! `keymap.json`; Enter or a double click replaces the first chord, or adds
//! one to an unbound action (`shortcut_dialog.rs`). The keymap is bound
//! again at once (`keymap::reload`), and the tab follows what is bound.
//!
//! The rows are `rows.rs`'s plain data.

mod rows;

pub use rows::{title, Row};

use crate::actions::{PopupConfirm, PopupDown, PopupPageDown, PopupPageUp, PopupUp};
use crate::assets::icon;
use crate::input::{InputEvent, TextInput};
use crate::keymap::{presentable, Loaded};
use crate::scrollbar::scrollbar;
use crate::search_tool::frame;
use crate::skin::{Cell, Skin};
use crate::theme::{Metrics, Theme};
use gpui::{
    div, prelude::*, px, uniform_list, AnyElement, App, Context, ElementId, Entity, EventEmitter,
    FocusHandle, Focusable, KeystrokeEvent, Pixels, Point, Render, ScrollStrategy, SharedString,
    Subscription, UniformListScrollHandle, Window,
};
use weep_keymap::Platform;

/// The key context of the tab: its arrows, pages and Enter.
pub const CONTEXT: &str = "KeymapTool";

#[derive(Clone, Debug, PartialEq)]
pub enum KeymapViewEvent {
    /// The "⋮" of the row of action `id` (or a right click on it), at `at`.
    RowMenu { id: &'static str, at: Point<Pixels> },
    /// The gear's "More Actions..." menu, at `at`.
    MoreActions { at: Point<Pixels> },
    /// Enter or a double click: the shortcut dialog for `id`, replacing
    /// `replace` (its first chord) or adding one to an unbound action.
    Edit {
        id: &'static str,
        replace: Option<String>,
    },
}

pub struct KeymapView {
    rows: Vec<Row>,
    /// The rows the query leaves, by index into `rows`.
    shown: Vec<usize>,
    /// The selected one among `shown`, and the one under the pointer.
    selected: usize,
    hovered: Option<usize>,
    search: Entity<TextInput>,
    /// The field records a shortcut instead of taking text (the keyboard
    /// button), and the shortcut it recorded last, in gpui's spelling.
    recording: bool,
    recorded: Option<String>,
    intercept: Option<Subscription>,
    scroll: UniformListScrollHandle,
    _loaded: Subscription,
}

impl EventEmitter<KeymapViewEvent> for KeymapView {}

impl Focusable for KeymapView {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.search.read(cx).focus_handle(cx)
    }
}

/// The rows from the keymap bound now.
pub fn current_rows(cx: &App) -> Vec<Row> {
    let keymap = cx
        .try_global::<Loaded>()
        .map(|l| l.keymap.clone())
        .unwrap_or_default();
    rows::rows(
        crate::keymap::ACTION_IDS,
        crate::keymap::aliases_of,
        &keymap,
        Platform::current(),
    )
}

/// Keys that only modify another: no shortcut on their own.
fn is_modifier(key: &str) -> bool {
    matches!(
        key,
        "shift" | "control" | "alt" | "platform" | "function" | "fn" | "capslock"
    )
}

impl KeymapView {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let search = cx.new(|cx| TextInput::new("Search actions", cx));
        cx.subscribe(&search, Self::on_input).detach();
        // The keymap bound again (an edit here, the selector, the file):
        // the rows follow, the selected action kept.
        let loaded = cx.observe_global::<Loaded>(|this, cx| {
            let id = this.selected_row().map(|r| r.id);
            this.rows = current_rows(cx);
            this.refilter(cx);
            if let Some(ix) =
                id.and_then(|id| this.shown.iter().position(|&i| this.rows[i].id == id))
            {
                this.selected = ix;
            }
            cx.notify();
        });
        let mut view = KeymapView {
            rows: current_rows(cx),
            shown: Vec::new(),
            selected: 0,
            hovered: None,
            search,
            recording: false,
            recorded: None,
            intercept: None,
            scroll: UniformListScrollHandle::new(),
            _loaded: loaded,
        };
        view.refilter(cx);
        view
    }

    pub fn selected_row(&self) -> Option<&Row> {
        self.shown.get(self.selected).map(|&i| &self.rows[i])
    }

    /// The row of action `id`, as bound now.
    pub fn row(&self, id: &str) -> Option<&Row> {
        self.rows.iter().find(|r| r.id == id)
    }

    /// Every row, for the shortcut dialog's conflicts.
    pub fn rows(&self) -> &[Row] {
        &self.rows
    }

    fn on_input(&mut self, _: Entity<TextInput>, event: &InputEvent, cx: &mut Context<Self>) {
        match event {
            InputEvent::Changed if !self.recording => {
                self.selected = 0;
                self.refilter(cx);
                self.scroll.scroll_to_item(0, ScrollStrategy::Top);
            }
            InputEvent::Submit { .. } => self.edit_selected(cx),
            _ => {}
        }
    }

    fn refilter(&mut self, cx: &mut Context<Self>) {
        let platform = Platform::current();
        let found: Vec<&Row> = match (&self.recorded, self.recording) {
            (Some(keystroke), true) => rows::bound_to(&self.rows, keystroke, platform),
            (None, true) => self.rows.iter().collect(),
            _ => rows::filter(&self.rows, self.search.read(cx).text()),
        };
        let ids: Vec<&str> = found.iter().map(|r| r.id).collect();
        self.shown = self
            .rows
            .iter()
            .enumerate()
            .filter(|(_, r)| ids.contains(&r.id))
            .map(|(i, _)| i)
            .collect();
        self.selected = self.selected.min(self.shown.len().saturating_sub(1));
        self.hovered = None;
        cx.notify();
    }

    /// The keyboard button: the field records the shortcut pressed while
    /// it has the focus ("Search shortcuts"), each one replacing the last,
    /// and the rows are those bound to it; again, back to the text.
    fn toggle_recording(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.recording = !self.recording;
        self.recorded = None;
        self.intercept = self.recording.then(|| {
            let this = cx.weak_entity();
            let field = self.search.read(cx).focus_handle(cx);
            cx.intercept_keystrokes(
                move |event: &KeystrokeEvent, window: &mut Window, cx: &mut App| {
                    if !field.is_focused(window) || is_modifier(&event.keystroke.key) {
                        return;
                    }
                    let keystroke = event.keystroke.unparse(os());
                    cx.stop_propagation();
                    let _ = this.update(cx, |view, cx| view.record(keystroke, cx));
                },
            )
        });
        let placeholder = if self.recording {
            "Search shortcuts"
        } else {
            "Search actions"
        };
        self.search.update(cx, |s, cx| {
            s.set_text("", cx);
            s.set_placeholder(placeholder, cx);
        });
        let handle = self.search.read(cx).focus_handle(cx);
        handle.focus(window, cx);
        self.selected = 0;
        self.refilter(cx);
    }

    fn record(&mut self, keystroke: String, cx: &mut Context<Self>) {
        let chord = weep_keymap::chord_from_gpui(&keystroke, Platform::current());
        self.search
            .update(cx, |s, cx| s.set_text(&presentable(&chord), cx));
        self.recorded = Some(keystroke);
        self.selected = 0;
        self.refilter(cx);
    }

    fn step(&mut self, delta: isize, cx: &mut Context<Self>) {
        let len = self.shown.len() as isize;
        if len > 0 {
            self.selected = (self.selected as isize + delta).clamp(0, len - 1) as usize;
            self.scroll
                .scroll_to_item(self.selected, ScrollStrategy::Nearest);
            cx.notify();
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
        self.edit_selected(cx);
    }

    /// Enter or a double click: replace the first chord, or add one.
    fn edit_selected(&mut self, cx: &mut Context<Self>) {
        if let Some(row) = self.selected_row() {
            let (id, replace) = (row.id, row.chords.first().cloned());
            cx.emit(KeymapViewEvent::Edit { id, replace });
        }
    }

    fn select(&mut self, ix: usize, cx: &mut Context<Self>) {
        if self.selected != ix {
            self.selected = ix;
            cx.notify();
        }
    }

    fn hover(&mut self, ix: Option<usize>, cx: &mut Context<Self>) {
        if self.hovered != ix {
            self.hovered = ix;
            cx.notify();
        }
    }

    /// A row's chords: Fleet's spelling joined by "or", each in a box of
    /// the editor's background on a selected or hovered row.
    fn chords(chords: &[String], boxed: bool, theme: &Theme, m: &Metrics) -> impl IntoElement {
        let mut out = div()
            .flex()
            .flex_shrink_0()
            .items_center()
            .gap(px(m.keymap_chord_gap));
        for (i, chord) in chords.iter().enumerate() {
            if i > 0 {
                out = out.child("or");
            }
            out = out.child(
                div()
                    .flex_shrink_0()
                    .when(boxed, |d| {
                        d.h(px(m.keymap_chord_height))
                            .flex()
                            .items_center()
                            .px(px(m.keymap_chord_pad_x))
                            .rounded(px(m.keymap_chord_radius))
                            .bg(theme.island_background)
                    })
                    .child(SharedString::from(presentable(chord))),
            );
        }
        out
    }

    fn render_rows(&self, theme: &Theme, m: &Metrics, cx: &Context<Self>) -> AnyElement {
        let entity = cx.entity();
        let theme = theme.clone();
        let m = *m;
        let tui = Skin::current(cx) == Skin::Tui;
        let cell = Cell::current(cx);
        let (row_h, wash_h, side, pad_l, pad_r) = if tui {
            (cell.h, cell.h, cell.w * 3., cell.w, cell.w)
        } else {
            (
                m.keymap_row_height,
                m.keymap_row_wash,
                m.keymap_side_width,
                m.keymap_row_pad_x,
                m.keymap_row_pad_right,
            )
        };
        uniform_list("keymap-rows", self.shown.len(), move |range, _, cx| {
            let this = entity.read(cx);
            range
                .map(|ix| {
                    let row = &this.rows[this.shown[ix]];
                    let id = row.id;
                    let selected = ix == this.selected;
                    let lit = selected || this.hovered == Some(ix);
                    let (press, menu, dbl, hover, more) = (
                        entity.clone(),
                        entity.clone(),
                        entity.clone(),
                        entity.clone(),
                        entity.clone(),
                    );
                    let wash =
                        div()
                            .id(ElementId::NamedInteger("keymap-row".into(), ix as u64))
                            .flex_1()
                            .min_w_0()
                            .h(px(wash_h))
                            .pl(px(pad_l))
                            .pr(px(pad_r))
                            .flex()
                            .items_center()
                            .gap(px(m.keymap_chord_gap * 2.))
                            .when(!tui, |d| d.rounded(px(m.popup_row_radius)))
                            .whitespace_nowrap()
                            .overflow_hidden()
                            .text_color(if selected {
                                theme.list_text_focused
                            } else {
                                theme.text_primary
                            })
                            .when(selected, |d| d.bg(theme.list_bg_focused))
                            .when(!selected && lit, |d| d.bg(theme.list_bg_hovered))
                            .on_mouse_down(gpui::MouseButton::Left, move |_, _, cx| {
                                press.update(cx, |this, cx| this.select(ix, cx))
                            })
                            .on_mouse_down(gpui::MouseButton::Right, move |e, _, cx| {
                                let at = e.position;
                                menu.update(cx, |this, cx| {
                                    this.select(ix, cx);
                                    cx.emit(KeymapViewEvent::RowMenu { id, at });
                                })
                            })
                            .on_click(move |e, _, cx| {
                                if e.click_count() == 2 {
                                    dbl.update(cx, |this, cx| this.edit_selected(cx))
                                }
                            })
                            .child(
                                div().flex_1().min_w_0().overflow_hidden().child(
                                    crate::label::fitted(SharedString::from(row.title.clone())),
                                ),
                            )
                            .child(Self::chords(&row.chords, lit && !tui, &theme, &m));
                    let more_button = div()
                        .id(ElementId::NamedInteger("keymap-more".into(), ix as u64))
                        .size(px(if tui { cell.h } else { m.keymap_button }))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(m.popup_row_radius))
                        .cursor_pointer()
                        .hover(|s| s.bg(theme.list_bg_hovered))
                        .on_click(move |e, _, cx| {
                            let at = e.position();
                            more.update(cx, |this, cx| {
                                this.select(ix, cx);
                                cx.emit(KeymapViewEvent::RowMenu { id, at });
                            })
                        })
                        .child(if tui {
                            div().child("⋮").into_any_element()
                        } else {
                            icon(
                                "expui/general/moreVertical",
                                m.icon_size,
                                theme.icon_primary,
                            )
                            .into_any_element()
                        });
                    div()
                        .id(ElementId::NamedInteger("keymap-line".into(), ix as u64))
                        .w_full()
                        .h(px(row_h))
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
                        .child(
                            div()
                                .w(px(side))
                                .h_full()
                                .flex_shrink_0()
                                .flex()
                                .items_center()
                                .justify_center()
                                .when(lit, |d| d.child(more_button)),
                        )
                        .into_any_element()
                })
                .collect()
        })
        .track_scroll(&self.scroll)
        .size_full()
        .into_any_element()
    }
}

/// gpui's name for this system, for a key press's spelling.
fn os() -> gpui::OperatingSystem {
    if cfg!(target_os = "macos") {
        gpui::OperatingSystem::Mac
    } else if cfg!(windows) {
        gpui::OperatingSystem::Windows
    } else {
        gpui::OperatingSystem::Linux
    }
}

impl Render for KeymapView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.global::<Theme>().clone();
        let m = *cx.global::<Metrics>();
        let tui = Skin::current(cx) == Skin::Tui;
        let cell = Cell::current(cx);
        let focused = self.search.read(cx).is_focused(window);
        let side = if tui {
            cell.w * 3.
        } else {
            m.keymap_side_width
        };
        let record = cx.entity();
        let gear = cx.entity();
        let field = if tui {
            div()
                .h(px(cell.h))
                .flex()
                .flex_1()
                .items_center()
                .gap(px(cell.w))
                .child(div().text_color(theme.text_secondary).child("›"))
                .child(div().flex_1().min_w_0().h_full().child(self.search.clone()))
        } else {
            frame(focused, window, &theme, &m)
                .h(px(m.keymap_field_height))
                .pl(px(m.settings_control_pad_x))
                .pr(px(m.keymap_field_pad_right))
                .gap(px(m.popup_row_icon_gap))
                // No action found: the ring turns red (the probe).
                .when(focused && self.shown.is_empty(), |d| {
                    d.border_color(theme.text_dangerous)
                })
                .child(icon(
                    "expui/general/search",
                    m.icon_size,
                    theme.icon_secondary,
                ))
                .child(div().flex_1().min_w_0().h_full().child(self.search.clone()))
        };
        let field = field.child(
            div()
                .id("keymap-record")
                .flex_shrink_0()
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .rounded(px(m.popup_row_radius))
                .when(self.recording, |d| d.bg(theme.list_bg_focused))
                .hover(|s| s.bg(theme.list_bg_hovered))
                .tooltip(crate::tooltip::Tooltip::text("Search by Shortcut"))
                .on_click(move |_, window, cx| {
                    record.update(cx, |this, cx| this.toggle_recording(window, cx))
                })
                .child(if tui {
                    div()
                        .text_color(if self.recording {
                            theme.text_primary
                        } else {
                            theme.text_secondary
                        })
                        .child("⌨")
                        .into_any_element()
                } else {
                    icon("weep/keyboard", m.icon_size, theme.icon_primary).into_any_element()
                }),
        );
        let gear_button = div()
            .id("keymap-gear")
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
                gear.update(cx, |_, cx| cx.emit(KeymapViewEvent::MoreActions { at }))
            })
            .child(if tui {
                div()
                    .text_color(theme.text_secondary)
                    .child("≡")
                    .into_any_element()
            } else {
                icon("expui/general/settings", m.icon_size, theme.icon_primary).into_any_element()
            });
        let base = self.scroll.0.borrow().base_handle.clone();
        let hover_out = cx.entity();
        div()
            .key_context(CONTEXT)
            .on_action(cx.listener(Self::up))
            .on_action(cx.listener(Self::down))
            .on_action(cx.listener(Self::page_up))
            .on_action(cx.listener(Self::page_down))
            .on_action(cx.listener(Self::confirm))
            .size_full()
            .flex()
            .justify_center()
            .px(px(m.settings_column_inset))
            .font_family(theme.ui_font.clone())
            .text_size(px(m.ui_font_size))
            .text_color(theme.text_primary)
            .child(
                div()
                    .w_full()
                    .when(!tui, |d| d.max_w(px(m.keymap_column_width + side)))
                    .min_w_0()
                    .h_full()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .mt(px(if tui { cell.h } else { m.keymap_field_top }))
                            .flex_shrink_0()
                            .flex()
                            .items_center()
                            .child(field)
                            .child(
                                div()
                                    .w(px(side))
                                    .flex_shrink_0()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .child(gear_button),
                            ),
                    )
                    .child(
                        div()
                            .id("keymap-list")
                            .mt(px(if tui { cell.h } else { m.keymap_list_gap }))
                            .flex_1()
                            .min_h_0()
                            .relative()
                            .on_hover(move |on, _, cx| {
                                if !*on {
                                    hover_out.update(cx, |this, cx| this.hover(None, cx))
                                }
                            })
                            .child(self.render_rows(&theme, &m, cx))
                            .child(scrollbar(
                                "keymap-scrollbar",
                                &base,
                                m.scrollbar_thumb,
                                &theme,
                                &m,
                            ))
                            .when(self.shown.is_empty(), |d| {
                                d.child(
                                    div()
                                        .absolute()
                                        .top(px(0.))
                                        .left(px(m.keymap_row_pad_x))
                                        .text_color(theme.text_secondary)
                                        .child("No actions found"),
                                )
                            }),
                    ),
            )
    }
}
