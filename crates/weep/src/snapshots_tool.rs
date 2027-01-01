//! The Snapshots tool (M10, the history lane): Fleet's
//! `new-snapshots-tool` / `jump-to-snapshots-tool`, "to inspect the local
//! history snapshots" (`fleet.plugins.localHistory.frontend`'s
//! documentation.yaml). The store is `weep-history`; the workspace answers
//! the tool's events (`workspace/snapshots.rs`).
//!
//! Fleet builds the tool on a commit list (`LocalHistoryCommitList`, with
//! row menus, a restore button and file plaques by their class names; no
//! shot shows it), so the rows here are the History tool's commit rows
//! (`git_commit_*`): a dot, the files the snapshot changed as the first
//! line (`weep_history::summary`) and its time in Fleet's date form as the
//! second. Newest first, for the whole workspace.
//!
//! - A click selects a row and opens the snapshot against the workspace as
//!   a diff tab; Up and Down move, Enter opens.
//! - The selected row shows a Restore button at its right (Fleet's
//!   `RestoreActionButton`; its place is an estimate); the right-click menu
//!   has Show Changes, Restore and Delete; the Delete key deletes.
//! - No snapshots: Fleet's empty tool with a button that takes one.
//!
//! The tui skin: one row per snapshot, `● summary … time`, the selected one
//! filled, `[ Restore ]` at its right end; the empty state as rows.

use crate::empty_state::{EmptyButton, EmptyState};
use crate::git_tool::tui_list;
use crate::label::fitted;
use crate::rust_tools::ToolShell;
use crate::skin::{self, Cell, RowScroll, Skin};
use crate::theme::{Metrics, Theme};
use crate::tooltip::Tooltip;
use gpui::{
    div, prelude::*, px, AnyElement, App, Context, ElementId, EventEmitter, FocusHandle, Focusable,
    KeyBinding, MouseButton, Render, ScrollHandle, SharedString, Window,
};
use std::rc::Rc;
use weep_history::Snapshot;

gpui::actions!(snapshots_tool, [DeleteSnapshot]);

/// What the tool asks of the workspace, by snapshot id.
#[derive(Clone, Debug)]
pub enum SnapshotsEvent {
    /// Show the snapshot against the workspace.
    Open(String),
    Restore(String),
    Delete(String),
    /// The row's menu at this window position.
    Menu(String, crate::menu::Origin),
    /// The empty state's button: take a snapshot now.
    Make,
}

pub struct SnapshotsTool {
    shell: ToolShell,
    snapshots: Vec<Snapshot>,
    /// The list has been read once (before that the tool shows nothing,
    /// not the empty state).
    loaded: bool,
    selected: usize,
    scroll: ScrollHandle,
    tui_scroll: RowScroll,
    reveal: bool,
}

/// The cells of a tui row's summary and of its time, in a row of `cols`
/// cells with a button of `button` cells (0: none): ` ● summary time
/// [ Restore ] `. The button is always whole. The time gives way first,
/// down to its first five letters and `…`, then goes; the summary is cut
/// before that only to eight cells (both estimates).
fn tui_row_cols(cols: usize, summary: usize, time: usize, button: usize) -> (usize, usize) {
    const LEAST_SUMMARY: usize = 8;
    const LEAST_TIME: usize = 6;
    // The mark's three cells, the blanks after the time and the button.
    let free = cols.saturating_sub(3 + 1 + button + 1);
    let left = free.saturating_sub(summary.min(LEAST_SUMMARY) + 1);
    let shown = time.min(left);
    if shown == 0 || (shown < time && shown < LEAST_TIME) {
        return (summary.min(free), 0);
    }
    (summary.min(free - shown - 1), shown)
}

impl EventEmitter<SnapshotsEvent> for SnapshotsTool {}

impl Focusable for SnapshotsTool {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.shell.focus_handle()
    }
}

fn bind_keys(cx: &mut App) {
    use std::sync::atomic::{AtomicBool, Ordering};
    static BOUND: AtomicBool = AtomicBool::new(false);
    if BOUND.swap(true, Ordering::SeqCst) {
        return;
    }
    let ctx = Some("SnapshotsTool");
    cx.bind_keys([
        KeyBinding::new("delete", DeleteSnapshot, ctx),
        KeyBinding::new("backspace", DeleteSnapshot, ctx),
    ]);
}

/// The tool with no snapshot (estimate: Fleet's words unseen).
fn nothing(cx: &mut Context<SnapshotsTool>) -> EmptyState {
    let this = cx.weak_entity();
    EmptyState {
        icon: "weep/snapshot",
        // `◶`: the tui font has `◶` and not `◷` (rule 3).
        glyph: "◶",
        title: "No snapshots",
        description: "Make a local history snapshot to keep the workspace as it is now",
        button: Some(EmptyButton {
            id: "snapshots-make",
            label: "Make Snapshot",
            chord: crate::keymap::hint_for(cx, "local-history/make-snapshot"),
            on_click: Rc::new(move |_, cx| {
                let _ = this.update(cx, |_, cx| cx.emit(SnapshotsEvent::Make));
            }),
        }),
    }
}

impl SnapshotsTool {
    pub fn new(cx: &mut Context<Self>) -> Self {
        bind_keys(cx);
        SnapshotsTool {
            shell: ToolShell::new(cx),
            snapshots: Vec::new(),
            loaded: false,
            selected: 0,
            scroll: ScrollHandle::new(),
            tui_scroll: RowScroll::default(),
            reveal: false,
        }
    }

    pub fn shell(&self) -> &ToolShell {
        &self.shell
    }

    /// The list read from the store, newest first; the selection stays on
    /// its snapshot when it is still there, else on the newest.
    pub fn set_snapshots(&mut self, snapshots: Vec<Snapshot>, cx: &mut Context<Self>) {
        let was = self.snapshots.get(self.selected).map(|s| s.id.clone());
        let first = self.snapshots.first().map(|s| s.id.clone());
        self.snapshots = snapshots;
        self.loaded = true;
        let new_first = self.snapshots.first().map(|s| s.id.clone());
        self.selected = if new_first != first {
            0
        } else {
            was.and_then(|id| self.snapshots.iter().position(|s| s.id == id))
                .unwrap_or(self.selected)
                .min(self.snapshots.len().saturating_sub(1))
        };
        self.reveal = true;
        cx.notify();
    }

    /// M12: every snapshot, newest first (Goto's snapshot rows).
    pub fn snapshots(&self) -> &[Snapshot] {
        &self.snapshots
    }

    /// M12: Goto chose snapshot `id`: its row selected and in view.
    pub fn select_id(&mut self, id: &str, cx: &mut Context<Self>) {
        if let Some(ix) = self.snapshots.iter().position(|s| s.id == id) {
            self.selected = ix;
            self.reveal = true;
            cx.notify();
        }
    }

    pub fn snapshot(&self, id: &str) -> Option<&Snapshot> {
        self.snapshots.iter().find(|s| s.id == id)
    }

    fn selected_id(&self) -> Option<String> {
        self.snapshots.get(self.selected).map(|s| s.id.clone())
    }

    fn confirm(&mut self, cx: &mut Context<Self>) {
        if let Some(id) = self.selected_id() {
            cx.emit(SnapshotsEvent::Open(id));
        }
    }

    fn delete(&mut self, _: &DeleteSnapshot, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(id) = self.selected_id() {
            cx.emit(SnapshotsEvent::Delete(id));
        }
    }

    fn click(&mut self, ix: usize, cx: &mut Context<Self>) {
        self.selected = ix;
        if let Some(id) = self.selected_id() {
            cx.emit(SnapshotsEvent::Open(id));
        }
        cx.notify();
    }

    fn menu(&mut self, ix: usize, at: impl Into<crate::menu::Origin>, cx: &mut Context<Self>) {
        self.selected = ix;
        if let Some(id) = self.selected_id() {
            cx.emit(SnapshotsEvent::Menu(id, at.into()));
        }
        cx.notify();
    }

    fn restore_selected(&mut self, cx: &mut Context<Self>) {
        if let Some(id) = self.selected_id() {
            cx.emit(SnapshotsEvent::Restore(id));
        }
    }
}

impl crate::list::ListKeys for SnapshotsTool {
    fn list_page(&self, _: &Window, cx: &App) -> usize {
        crate::list::scroll_page(&self.scroll, cx)
    }
    fn list_len(&mut self, _: &mut Context<Self>) -> usize {
        self.snapshots.len()
    }
    fn list_cursor(&mut self, _: &mut Context<Self>) -> Option<usize> {
        Some(self.selected)
    }
    fn list_set_cursor(&mut self, ix: usize, _: &mut Window, cx: &mut Context<Self>) {
        self.selected = ix;
        self.reveal = true;
        cx.notify();
    }
    fn list_confirm(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.confirm(cx);
    }
    fn list_context_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected < self.snapshots.len() {
            let at = self.shell.anchor.menu(window.mouse_position());
            self.menu(self.selected, at, cx);
        }
    }
}

fn compact_row(width: f32, date: f32, restore: f32, m: &Metrics) -> bool {
    let button = restore.ceil() + 2. * (m.text_button_pad_x + m.button_pad_x + m.control_border);
    let pads = 2. * m.panel_pad_x + m.git_commit_text_x + m.debug_row_pad + m.debug_chevron_gap;
    width < pads + button + date.ceil()
}

impl Render for SnapshotsTool {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.selected >= self.snapshots.len() {
            self.selected = self.snapshots.len().saturating_sub(1);
        }
        let root = crate::list::keys(self.shell.list_root("SnapshotsTool", cx), cx)
            .on_action(cx.listener(Self::delete));
        if !self.loaded {
            return root;
        }
        if self.snapshots.is_empty() {
            return self
                .shell
                .empty_actions(root, nothing(cx), Vec::new(), window, cx);
        }
        let body = if Skin::current(cx) == Skin::Tui {
            self.render_tui(window, cx)
        } else {
            let tool = cx.entity();
            gpui::container_query(move |size, window, cx| {
                tool.update(cx, |tool, cx| {
                    tool.render_fleet(size.width.into(), window, cx)
                })
            })
            .size_full()
            .into_any_element()
        };
        root.child(body)
    }
}

impl SnapshotsTool {
    fn render_fleet(
        &mut self,
        width: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = cx.global::<Theme>().clone();
        let m = *cx.global::<Metrics>();
        let focused = self.shell.focus_handle().is_focused(window);
        let entity = cx.entity();
        let anchor = self.shell.anchor.clone();
        if self.reveal {
            self.reveal = false;
            self.scroll.scroll_to_item(self.selected);
        }
        let compact = compact_row(
            width,
            theme.ui_text_width("00:00 Sep 30", window),
            theme.ui_text_width("Restore", window),
            &m,
        );
        let selected = self.selected;
        let rows: Vec<AnyElement> = self
            .snapshots
            .iter()
            .enumerate()
            .map(|(ix, s)| {
                let is_selected = ix == selected;
                let click = entity.clone();
                let menu = entity.clone();
                let restore = entity.clone();
                let time = weep_history::format_time(s.time, s.offset);
                let short = if compact {
                    time.split_once(' ')
                } else {
                    time.rsplit_once(',')
                }
                .map(|(date, _)| date.to_owned().into());
                let title = weep_history::summary(s);
                div()
                    .id(ElementId::NamedInteger("snapshot".into(), ix as u64))
                    .h(px(m.git_commit_row))
                    .flex_shrink_0()
                    .relative()
                    .pl(px(if compact {
                        m.debug_row_pad
                    } else {
                        m.git_commit_text_x
                    }))
                    .pr(px(m.debug_row_pad))
                    .flex()
                    .items_center()
                    .gap(px(m.debug_chevron_gap))
                    .rounded(px(m.tree_row_radius))
                    .cursor_pointer()
                    .when(is_selected && focused, |d| d.bg(theme.list_bg_focused))
                    .when(is_selected && !focused, |d| d.bg(theme.list_bg_selected))
                    .when(!is_selected, |d| d.hover(|s| s.bg(theme.list_bg_hovered)))
                    .on_click(move |_, _, cx| click.update(cx, |this, cx| this.click(ix, cx)))
                    .on_mouse_down(MouseButton::Right, move |e, _, cx| {
                        let at = e.position;
                        menu.update(cx, |this, cx| this.menu(ix, at, cx));
                    })
                    .when(is_selected, |d| d.child(anchor.child()))
                    .when(!compact, |row| {
                        row.child(
                            div()
                                .absolute()
                                .left(px(m.git_commit_dot_x))
                                .top(px((m.git_commit_row - m.git_commit_dot) / 2.))
                                .size(px(m.git_commit_dot))
                                .rounded_full()
                                .bg(theme.text_tertiary),
                        )
                    })
                    .child(
                        div()
                            .id(("snapshot-label", ix))
                            .tooltip(Tooltip::with_detail(title.clone(), time.clone()))
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .h(px(m.git_commit_line))
                                    .flex()
                                    .items_center()
                                    .whitespace_nowrap()
                                    .overflow_hidden()
                                    .text_color(theme.text_primary)
                                    .child(div().min_w_0().overflow_hidden().child(fitted(title))),
                            )
                            .child(
                                div()
                                    .h(px(m.git_commit_line))
                                    .flex()
                                    .items_center()
                                    .whitespace_nowrap()
                                    .overflow_hidden()
                                    .text_color(theme.text_secondary)
                                    .child(
                                        div()
                                            .min_w_0()
                                            .overflow_hidden()
                                            .child(fitted(time).compact(short)),
                                    ),
                            ),
                    )
                    .when(is_selected, |d| {
                        d.child(
                            crate::dialog::button_frame(
                                ElementId::NamedInteger("snapshot-restore".into(), ix as u64),
                                crate::dialog::ButtonKind::Secondary,
                                false,
                                &theme,
                                &m,
                            )
                            .map(|button| {
                                if compact {
                                    button
                                        .w(px(m.button_height))
                                        .px_0()
                                        .tooltip(Tooltip::text("Restore Snapshot…"))
                                        .child(crate::assets::icon(
                                            "expui/general/undo",
                                            m.icon_size,
                                            theme.button_secondary_text,
                                        ))
                                } else {
                                    button.child("Restore")
                                }
                            })
                            .on_click(move |_, _, cx| {
                                cx.stop_propagation();
                                restore.update(cx, |this, cx| this.restore_selected(cx));
                            }),
                        )
                    })
                    .into_any_element()
            })
            .collect();
        div()
            .id("snapshots")
            .size_full()
            .pt(px(m.git_field_top))
            .px(px(m.panel_pad_x))
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .flex()
            .flex_col()
            .map(|d| theme.ui_text(d))
            .children(rows)
            .child(crate::scrollbar::top_fade(&self.scroll, &theme, &m))
            .into_any_element()
    }

    fn render_tui(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.global::<Theme>().clone();
        let cell = Cell::current(cx);
        let (cols, rows) = self.shell.tui_grid();
        let focused = self.shell.focus_handle().is_focused(window);
        let entity = cx.entity();
        let anchor = self.shell.anchor.clone();
        let total = self.snapshots.len();
        if self.reveal {
            self.reveal = false;
            crate::file_tree::reveal_rows(&mut self.tui_scroll, Some(self.selected), total, rows);
        }
        self.tui_scroll.top = self.tui_scroll.top.min(total.saturating_sub(rows));
        let top = self.tui_scroll.top;
        let selected = self.selected;
        let children: Vec<AnyElement> = self
            .snapshots
            .iter()
            .enumerate()
            .skip(top)
            .take(rows)
            .map(|(ix, s)| {
                let is_selected = ix == selected;
                let click = entity.clone();
                let menu = entity.clone();
                let restore = entity.clone();
                let time = weep_history::format_time(s.time, s.offset);
                let button = if is_selected { "[ Restore ]" } else { "" };
                let summary = weep_history::summary(s);
                let (summary_cols, time_cols) = tui_row_cols(
                    cols,
                    Cell::text_cols(&summary),
                    Cell::text_cols(&time),
                    Cell::text_cols(button),
                );
                let summary = skin::fit_text(&summary, summary_cols);
                let time = skin::fit_text(&time, time_cols);
                div()
                    .id(ElementId::NamedInteger(
                        "snapshot".into(),
                        (ix - top) as u64,
                    ))
                    .h(px(cell.h))
                    .w(cell.cols(cols))
                    .flex_shrink_0()
                    .flex()
                    .whitespace_nowrap()
                    .overflow_hidden()
                    .cursor_pointer()
                    .when(is_selected && focused, |d| d.bg(theme.list_bg_focused))
                    .when(is_selected && !focused, |d| d.bg(theme.list_bg_selected))
                    .when(!is_selected, |d| d.hover(|s| s.bg(theme.list_bg_hovered)))
                    .on_click(move |_, _, cx| click.update(cx, |this, cx| this.click(ix, cx)))
                    .on_mouse_down(MouseButton::Right, move |e, _, cx| {
                        let at = e.position;
                        menu.update(cx, |this, cx| this.menu(ix, at, cx));
                    })
                    .when(is_selected, |d| d.child(anchor.child()))
                    .child(
                        div()
                            .w(cell.cols(3))
                            .flex_shrink_0()
                            .text_color(theme.text_tertiary)
                            .child(" ● "),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_color(theme.list_text)
                            .child(SharedString::from(summary)),
                    )
                    .when(!time.is_empty(), |d| {
                        d.child(div().w(px(cell.w)).flex_shrink_0()).child(
                            div()
                                .flex_shrink_0()
                                .text_color(theme.list_text_secondary)
                                .child(SharedString::from(time)),
                        )
                    })
                    .child(div().w(px(cell.w)).flex_shrink_0())
                    .when(is_selected, |d| {
                        d.child(
                            skin::button("snapshot-restore", "Restore", false, &theme, cell)
                                .on_click(move |_, _, cx| {
                                    cx.stop_propagation();
                                    restore.update(cx, |this, cx| this.restore_selected(cx));
                                }),
                        )
                        .child(div().w(px(cell.w)).flex_shrink_0())
                    })
                    .into_any_element()
            })
            .collect();
        tui_list(
            "snapshots",
            &entity,
            |this: &mut SnapshotsTool| &mut this.tui_scroll,
            top,
            total,
            cols,
            rows,
            div()
                .flex()
                .flex_col()
                .children(children)
                .into_any_element(),
            cell,
            &self.shell.tui_bars(),
        )
        .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::{compact_row, tui_row_cols, Metrics};

    #[test]
    fn narrow_snapshots_preserve_the_label_and_a_restore_action() {
        for zoom in [0.8, 1., 1.15, 1.55, 2.] {
            let m = Metrics::at(zoom);
            let compact = |width| compact_row(width, 80. * zoom, 46. * zoom, &m);
            assert!(compact(130. * zoom));
            assert!(!compact(280. * zoom));
            assert!(!compact(230. * zoom));
            assert!(compact_row(230. * zoom, 120. * zoom, 85. * zoom, &m));
        }
    }

    #[test]
    fn a_narrow_rows_time_gives_way_before_its_summary() {
        // "External change" (15), "yesterday 10:20" (15), `[ Restore ]`.
        assert_eq!(tui_row_cols(60, 15, 15, 11), (15, 15));
        assert_eq!(tui_row_cols(60, 80, 15, 11), (28, 15));
        // 280 px and the least panel, 200 px.
        assert_eq!(tui_row_cols(32, 15, 15, 11), (8, 7));
        assert_eq!(tui_row_cols(22, 15, 15, 11), (6, 0));
        // A row without the button.
        assert_eq!(tui_row_cols(22, 15, 15, 0), (8, 8));
        assert_eq!(tui_row_cols(0, 15, 15, 0), (0, 0));
        // Whatever the width, the row's cells fit in it.
        for cols in 16..80 {
            for button in [0, 11] {
                let (summary, time) = tui_row_cols(cols, 15, 15, button);
                let time = if time == 0 { 0 } else { time + 1 };
                assert!(3 + summary + time + 1 + button < cols, "{cols}");
            }
        }
    }
}
