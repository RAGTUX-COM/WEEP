use super::*;
use crate::list::{self, ListKeys};
use std::{collections::HashSet, path::Path, sync::Arc};

pub(super) enum DetailsEvent {
    Open { path: PathBuf, pin: bool },
    Edit(PathBuf, Arc<RevisionDiff>),
    Group(crate::menu::Origin),
}

pub(super) struct CommitDetails {
    commit: Commit,
    diff: Option<Arc<RevisionDiff>>,
    root: PathBuf,
    expanded: bool,
    grouped: bool,
    folded: HashSet<PathBuf>,
    rows: Vec<TreeRow>,
    cursor: Option<usize>,
    /// Moving up to a folder does not change the open diff card.
    preview: Option<usize>,
    message_scroll: ScrollHandle,
    scroll: ScrollHandle,
    files: FocusHandle,
    options: FocusHandle,
    title: FocusHandle,
    anchor: list::Anchor,
    file_anchor: list::Anchor,
}

impl EventEmitter<DetailsEvent> for CommitDetails {}

impl Focusable for CommitDetails {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.files.clone()
    }
}

impl CommitDetails {
    pub(super) fn new(
        commit: Commit,
        root: PathBuf,
        grouped: bool,
        cx: &mut Context<Self>,
    ) -> Self {
        Self {
            commit,
            expanded: false,
            grouped,
            folded: HashSet::new(),
            rows: Vec::new(),
            cursor: None,
            preview: None,
            diff: None,
            root,
            message_scroll: ScrollHandle::new(),
            scroll: ScrollHandle::new(),
            files: cx.focus_handle(),
            options: cx.focus_handle(),
            title: cx.focus_handle(),
            anchor: list::Anchor::default(),
            file_anchor: list::Anchor::default(),
        }
    }

    pub(super) fn id(&self) -> &str {
        &self.commit.id
    }

    fn entries(&self) -> &[StatusEntry] {
        self.diff.as_ref().map_or(&[], |d| &d.entries)
    }

    pub(super) fn show_files(
        &mut self,
        diff: Arc<RevisionDiff>,
        path: Option<&Path>,
        cx: &mut Context<Self>,
    ) {
        if self.diff.is_none() {
            self.diff = Some(diff);
            self.rebuild();
            self.cursor = self.file_row(0);
            cx.notify();
        }
        if let Some(path) = path {
            self.select_file(path, cx);
        }
    }

    pub(super) fn focus_stops(&self) -> Vec<FocusHandle> {
        let mut stops = vec![self.options.clone()];
        if !self.commit.body.is_empty() {
            stops.push(self.title.clone());
        }
        if !self.rows.is_empty() {
            stops.push(self.files.clone());
        }
        stops
    }

    pub(super) fn grouped(&self) -> bool {
        self.grouped
    }

    pub(super) fn set_grouped(&mut self, grouped: bool, cx: &mut Context<Self>) {
        if self.grouped == grouped {
            return;
        }
        let file = match self.selected() {
            Some(TreeRow::File { ix, .. }) => Some(*ix),
            Some(TreeRow::Folder { files, .. }) => folder_file(files, self.preview),
            None => None,
        };
        self.grouped = grouped;
        self.folded.clear();
        self.rebuild();
        self.cursor = file.and_then(|ix| self.file_row(ix));
        self.reveal(cx);
    }

    fn select_file(&mut self, path: &Path, cx: &mut Context<Self>) {
        let Some(ix) = self.entries().iter().position(|e| e.path == path) else {
            return;
        };
        self.preview = Some(ix);
        if !self.folded.is_empty() {
            let relative = path.strip_prefix(&self.root).unwrap_or(path);
            let before = self.folded.len();
            self.folded.retain(|d| !relative.starts_with(d));
            if self.folded.len() != before {
                self.rebuild();
            }
        }
        self.cursor = self.file_row(ix);
        self.reveal(cx);
    }

    fn rebuild(&mut self) {
        self.rows = if self.grouped {
            let entries: Vec<_> = self.entries().iter().collect();
            let name = self.root.file_name().unwrap_or_default().to_string_lossy();
            tree_rows(&entries, &self.root, &name, &self.folded)
        } else {
            flat_rows(self.entries().len())
        };
    }

    fn file_row(&self, file: usize) -> Option<usize> {
        self.rows
            .iter()
            .position(|row| matches!(row, TreeRow::File { ix, .. } if *ix == file))
    }

    fn selected(&self) -> Option<&TreeRow> {
        self.rows.get(self.cursor?)
    }

    fn reveal(&self, cx: &mut Context<Self>) {
        if let Some(ix) = self.cursor {
            self.scroll.scroll_to_item(ix);
        }
        cx.notify();
    }

    fn activate(&mut self, pin: bool, cx: &mut Context<Self>) {
        match self.selected() {
            Some(TreeRow::File { ix, .. }) => {
                let path = self.entries()[*ix].path.clone();
                self.preview = Some(*ix);
                cx.emit(DetailsEvent::Open { path, pin });
            }
            Some(TreeRow::Folder { dir, .. }) => {
                let dir = dir.clone();
                if !self.folded.remove(&dir) {
                    self.folded.insert(dir);
                }
                self.rebuild();
                self.reveal(cx);
            }
            None => {}
        }
    }

    fn toggle_message(&mut self, cx: &mut Context<Self>) {
        self.expanded = !self.expanded;
        self.message_scroll.set_offset(Default::default());
        self.reveal(cx);
    }

    fn group_menu(&self, window: &Window, cx: &mut Context<Self>) {
        cx.emit(DetailsEvent::Group(
            self.anchor.menu(window.mouse_position()),
        ));
    }
}

fn folder_file(files: &[usize], preview: Option<usize>) -> Option<usize> {
    preview
        .filter(|ix| files.contains(ix))
        .or_else(|| files.first().copied())
}

fn flat_rows(count: usize) -> Vec<TreeRow> {
    (0..count)
        .map(|ix| TreeRow::File { ix, depth: 0 })
        .collect()
}

impl ListKeys for CommitDetails {
    fn list_len(&mut self, _: &mut Context<Self>) -> usize {
        self.rows.len()
    }

    fn list_cursor(&mut self, _: &mut Context<Self>) -> Option<usize> {
        self.cursor
    }

    fn list_page(&self, window: &Window, cx: &App) -> usize {
        crate::list::page_rows(
            self.scroll.bounds().size.height,
            file_height(&Metrics::for_window(window, cx)),
        )
    }

    fn list_focus(&self) -> Option<FocusHandle> {
        Some(self.files.clone())
    }

    fn list_set_cursor(&mut self, ix: usize, _: &mut Window, cx: &mut Context<Self>) {
        if ix >= self.rows.len() {
            return;
        }
        let changed = self.cursor != Some(ix);
        self.cursor = Some(ix);
        reveal_git_row(&self.scroll, ix);
        cx.notify();
        if changed && matches!(self.selected(), Some(TreeRow::File { .. })) {
            self.activate(false, cx);
        }
    }

    fn list_left(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(ix) = self.cursor else { return };
        let depth = match &self.rows[ix] {
            TreeRow::Folder { dir, .. } if !self.folded.contains(dir) => {
                self.activate(false, cx);
                return;
            }
            TreeRow::Folder { depth, .. } | TreeRow::File { depth, .. } => *depth,
        };
        if let Some(parent) = self.rows[..ix]
            .iter()
            .rposition(|r| matches!(r, TreeRow::Folder { depth: d, .. } if *d < depth))
        {
            self.list_set_cursor(parent, window, cx);
        }
    }

    fn list_right(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(TreeRow::Folder { dir, .. }) = self.selected() {
            if self.folded.contains(dir) {
                self.activate(false, cx);
            } else if let Some(ix) = self.cursor {
                self.list_set_cursor(ix + 1, window, cx);
            }
        }
    }

    fn list_confirm(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.activate(true, cx);
    }

    fn list_open_in_tab(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.activate(true, cx);
    }

    fn list_select(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.activate(false, cx);
    }

    fn list_navigate_edit(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        if let (Some(TreeRow::File { ix, .. }), Some(diff)) = (self.selected(), &self.diff) {
            cx.emit(DetailsEvent::Edit(
                diff.entries[*ix].path.clone(),
                diff.clone(),
            ));
        }
    }

    fn list_context_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(ix) = self.cursor else { return };
        self.reveal(cx);
        cx.on_next_frame(window, move |_, window, cx| {
            cx.on_next_frame(window, move |this, window, cx| {
                if this.cursor == Some(ix) && this.files.is_focused(window) {
                    cx.emit(DetailsEvent::Group(
                        this.file_anchor.menu(window.mouse_position()),
                    ));
                }
            });
        });
    }
}

impl CommitDetails {
    fn message(
        &self,
        theme: &Theme,
        m: &Metrics,
        window: &Window,
        cx: &Context<Self>,
    ) -> gpui::Div {
        let entity = cx.entity();
        let options = crate::toolbar::icon_button("history-options", "weep/sliders", theme, m)
            .relative()
            .size(px(m.button_height))
            .child(self.anchor.child())
            .on_click(cx.listener(|this, _, window, cx| this.group_menu(window, cx)));
        let options = focus_cycle::stop(options, &self.options, move |window, cx| {
            entity.update(cx, |this, cx| this.group_menu(window, cx));
        });
        let metadata = div()
            .min_h(px(m.git_header_height))
            .pl(px(m.panel_pad_x))
            .pr(px(m.git_rows_gap))
            .flex()
            .items_center()
            .gap(px(m.git_header_gap))
            .text_color(theme.text_secondary)
            .child(
                crate::label::wrapped(
                    format!(
                        "{}   {}, {}",
                        self.commit.short_id,
                        self.commit.author,
                        weep_git::format_iso(&self.commit.date)
                    ),
                    Some(2),
                )
                .flex_1(),
            )
            .child(focus_cycle::ring(
                options,
                self.options.is_focused(window),
                m.button_radius,
                theme,
                m,
            ));

        let expandable = !self.commit.body.is_empty();
        let title = div()
            .id("history-message")
            .relative()
            .mt(px(if expandable {
                m.panel_pad_x
            } else {
                m.git_rows_gap
            }))
            .min_h(px(m.git_header_height))
            .px(px(m.panel_pad_x))
            .flex()
            .items_center()
            .child(
                div()
                    .min_w_0()
                    .font_weight(FontWeight::SEMIBOLD)
                    .when(expandable && !self.expanded, |s| s.truncate())
                    .child(self.commit.summary.clone()),
            )
            .when(expandable, |d| {
                let entity = cx.entity();
                let chevron = if self.expanded {
                    "expui/general/chevronUp"
                } else {
                    "expui/general/chevronDown"
                };
                let d = d
                    .cursor_pointer()
                    .rounded(px(m.button_radius))
                    .hover(|s| s.bg(theme.ghost_hovered))
                    .active(|s| s.bg(theme.ghost_pressed))
                    .child(icon(chevron, m.icon_size, theme.icon_primary))
                    .on_click(cx.listener(|this, _, _, cx| this.toggle_message(cx)));
                let d = focus_cycle::stop(d, &self.title, move |_, cx| {
                    entity.update(cx, |this, cx| this.toggle_message(cx));
                });
                focus_cycle::ring(d, self.title.is_focused(window), m.button_radius, theme, m)
            });

        div()
            .flex_shrink_0()
            .flex()
            .flex_col()
            .pt(px(m.git_unsynced_top))
            .pb(px(m.history_chip_gap))
            .line_height(px(m.history_commit_line))
            .whitespace_normal()
            .child(metadata)
            .child(title)
            .when(self.expanded, |d| {
                d.child(
                    div()
                        .px(px(m.panel_pad_x))
                        .py(px(m.history_chip_gap))
                        .child(self.commit.body.clone()),
                )
            })
    }

    fn row_content(&self, row: &TreeRow, theme: &Theme, m: &Metrics) -> gpui::Div {
        let content = div()
            .flex_1()
            .min_w_0()
            .flex()
            .items_center()
            .whitespace_nowrap()
            .overflow_hidden();
        match row {
            TreeRow::File { ix, depth } => content
                .pl(px(*depth as f32 * m.git_tree_indent))
                .child(file_caption(&self.entries()[*ix], theme, m)),
            TreeRow::Folder {
                dir,
                label,
                depth,
                files,
            } => {
                let chevron = if self.folded.contains(dir) {
                    "expui/general/chevronRight"
                } else {
                    "expui/general/chevronDown"
                };
                content
                    .pl(px(*depth as f32 * m.git_tree_indent))
                    .child(
                        div()
                            .w(px(m.git_glyph_x + m.git_folder_chevron_shift))
                            .flex_shrink_0()
                            .flex()
                            .justify_end()
                            .child(icon(chevron, m.icon_size, theme.icon_primary)),
                    )
                    .child(div().ml(px(m.git_folder_name_gap)).child(label.clone()))
                    .child(
                        div()
                            .ml(px(m.git_count_gap))
                            .text_color(theme.text_secondary)
                            .child(files_label(files.len())),
                    )
            }
        }
    }
}

impl Render for CommitDetails {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.global::<Theme>().clone();
        let m = Metrics::for_git(window, cx);
        let focused = self.files.is_focused(window);
        let selection = if focused {
            theme.list_bg_focused
        } else {
            theme.list_bg_selected
        };
        let list = div()
            .id("history-detail-files")
            .key_context(list::context("HistoryDetailFiles"))
            .track_focus(&self.files)
            .children(self.rows.iter().enumerate().map(|(ix, row)| {
                let selected = self.cursor == Some(ix);
                div()
                    .id(ElementId::NamedInteger(
                        "history-detail-file".into(),
                        ix as u64,
                    ))
                    .flex_shrink_0()
                    .h(px(file_height(&m)))
                    .mb(px(m.git_rows_gap))
                    .when(selected, |row| {
                        row.relative().child(self.file_anchor.child())
                    })
                    .on_click(
                        cx.listener(move |this, event: &gpui::ClickEvent, window, cx| {
                            let Some(row) = this.rows.get(ix) else { return };
                            if event.click_count() > 1 && matches!(row, TreeRow::Folder { .. }) {
                                return;
                            }
                            this.files.focus(window, cx);
                            this.cursor = Some(ix);
                            this.activate(event.click_count() == 2, cx);
                            cx.notify();
                        }),
                    )
                    .flex()
                    .items_center()
                    .rounded(px(m.popup_row_radius))
                    .when(selected, |d| d.bg(selection))
                    .when(!selected, |d| d.hover(|s| s.bg(theme.list_bg_hovered)))
                    .child(self.row_content(row, &theme, &m))
            }));
        div()
            .size_full()
            .min_h_0()
            .flex()
            .flex_col()
            .map(|d| theme.ui_text(d))
            .text_color(theme.text_primary)
            .child(
                div()
                    .mx(px(m.panel_pad_x))
                    .h(px(m.git_split_gap))
                    .flex_shrink_0()
                    .bg(theme.background_primary),
            )
            .child(focus_cycle::scrolls(&self.message_scroll))
            .child(
                git_list(
                    div()
                        .id("history-message-scroll")
                        .child(self.message(&theme, &m, window, cx)),
                    "history-message-bar",
                    &self.message_scroll,
                    &theme,
                    &m,
                )
                .flex_initial()
                .max_h(px(m.git_unsynced_top
                    + 2. * m.git_header_height
                    + m.panel_pad_x
                    + 8. * m.history_commit_line)),
            )
            .child(focus_cycle::scrolls_end())
            .child(focus_cycle::scrolls(&self.scroll))
            .child(
                git_list(
                    list::keys(list, cx),
                    "history-detail-bar",
                    &self.scroll,
                    &theme,
                    &m,
                )
                .min_h(px(m.git_row)),
            )
            .child(focus_cycle::scrolls_end())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ungrouping_a_closed_folder_keeps_its_preview() {
        assert_eq!(folder_file(&[2, 4], Some(4)), Some(4));
        assert_eq!(folder_file(&[2, 4], Some(1)), Some(2));
        assert_eq!(folder_file(&[2, 4], None), Some(2));
    }
}
