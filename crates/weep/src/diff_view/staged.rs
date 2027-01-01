use super::gutter::{Mark, Marker};
use super::{
    highlights, CardColumns, CardRows, DiffRow, DiffView, Metrics, Side, SplitRows, Theme, Tone,
};
use crate::editor::expanded_text;
use gpui::{div, prelude::*, px, AnyElement, Context, ElementId, MouseButton, SharedString};
use weep_git::FilePatch;

pub(super) struct Preview {
    pub edit: usize,
    pub before: usize,
    pub lines: Vec<Side>,
}

impl SplitRows {
    pub(super) fn preview(&self, edit: usize) -> Option<&Preview> {
        let pos = self.previews.binary_search_by_key(&edit, |p| p.edit).ok()?;
        Some(&self.previews[pos])
    }

    pub(super) fn digits(&self) -> usize {
        let n = self
            .previews
            .last()
            .and_then(|p| p.lines.last())
            .map_or(1, |s| s.number);
        super::gutter::digits(&self.paired).max(n.ilog10() as usize + 1)
    }
    fn toggle_preview(&mut self, edit: usize, patch: &FilePatch) -> bool {
        let pos = match self.previews.binary_search_by_key(&edit, |p| p.edit) {
            Ok(pos) => {
                self.previews.remove(pos);
                return true;
            }
            Err(pos) => pos,
        };
        let Some(hunk) = patch.hunks.get(edit) else {
            return false;
        };
        let before = self.paired.iter().enumerate().find_map(|(i, row)| {
            let DiffRow::Pair {
                marker: Some(m),
                new,
                ..
            } = row
            else {
                return None;
            };
            if m.edit != edit {
                return None;
            }
            match m.style {
                Mark::Deletion { after } => Some(i + usize::from(after)),
                Mark::Line { added: false, .. } if new.is_none() => Some(i),
                Mark::Line {
                    added: false,
                    last: true,
                    ..
                } => Some(i + 1),
                _ => None,
            }
        });
        let Some(before) = before else { return false };
        let Ok(text) = hunk.removed_lines() else {
            return false;
        };
        let lines = text
            .into_iter()
            .enumerate()
            .map(|(i, line)| Side {
                number: hunk.old_start + i,
                text: line.to_owned().into(),
                spans: Vec::new(),
            })
            .collect();
        self.previews.insert(
            pos,
            Preview {
                edit,
                before,
                lines,
            },
        );
        true
    }
}

impl DiffView {
    pub(super) fn toggle_index(&mut self, card: usize, edit: usize) -> Option<()> {
        let key = &self.sources.get(card)?.key;
        let file = self.loaded.get(key)?.as_ref().ok()?;
        let patch = file.index.as_ref().ok()?.unstaged.as_ref()?;
        let CardRows::Split(rows) = self.rows.get_mut(key)? else {
            return None;
        };
        if !rows.toggle_preview(edit, patch) {
            return None;
        }
        rows.viewport.reset_widths();
        Some(())
    }

    pub(super) fn index_bar(
        &self,
        card: usize,
        row: usize,
        marker: Marker,
        theme: &Theme,
        m: &Metrics,
        cx: &Context<Self>,
    ) -> AnyElement {
        let width = px(m.diff_marker_width);
        let bar = div().absolute().left_0().w(width);
        let bar = match marker.style {
            Mark::Line { added, first, last } => bar
                .top_0()
                .bottom_0()
                .bg(if added {
                    theme.git_added_bg
                } else {
                    theme.git_modified_bg
                })
                .when(first, |d| d.rounded_t(width / 2.))
                .when(last, |d| d.rounded_b(width / 2.)),
            Mark::Deletion { after } => bar
                .h(px(m.diff_deletion_height))
                .bg(theme.git_deleted_bg)
                .when(after, |d| d.bottom_0())
                .when(!after, |d| d.top_0()),
        };
        if !marker.opens() {
            return bar.into_any_element();
        }
        let edit = marker.edit;
        let generation = self.load_generation;
        div()
            .id(ElementId::NamedInteger(
                format!("diff-marker-{card}").into(),
                row as u64,
            ))
            .absolute()
            .left_0()
            .top_0()
            .bottom_0()
            .w(px(m.diff_wash_inset))
            .cursor_pointer()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(move |this, _, window, cx| {
                cx.stop_propagation();
                if generation != this.load_generation || this.toggle_index(card, edit).is_none() {
                    return;
                }
                this.focus_handle.focus(window, cx);
                this.enter_card(card, None);
                cx.notify();
            }))
            .child(bar)
            .into_any_element()
    }

    fn preview_wash(
        &self,
        card: usize,
        preview: &Preview,
        columns: &CardColumns,
        theme: &Theme,
        m: &Metrics,
    ) -> Option<gpui::Div> {
        let CardRows::Split(rows) = self.rows.get(&self.sources[card].key)? else {
            return None;
        };
        let above = rows.paired.get(preview.before.checked_sub(1)?)?;
        let DiffRow::Pair {
            look: Some(look),
            marker: Some(mark),
            ..
        } = above
        else {
            return None;
        };
        if mark.edit != preview.edit {
            return None;
        }
        let inset = if look.last_old {
            columns.gutter.old_width + columns.gutter.old_gap + m.diff_number_gap
        } else {
            m.diff_wash_inset
        };
        let wash = columns
            .old
            .continuation(look.change, m)
            .absolute()
            .top_0()
            .bottom_0()
            .left(px(m.diff_wash_edge))
            .right(px(inset + m.diff_separator / 2.))
            .overflow_hidden()
            .bg(look.tone.wash(theme));
        Some(
            div()
                .absolute()
                .top_0()
                .bottom_0()
                .left_0()
                .w(gpui::relative(0.5))
                .child(wash),
        )
    }

    pub(super) fn preview_lines(
        &self,
        card: usize,
        preview: &Preview,
        layout: &CardColumns,
        m: Metrics,
        cx: &Context<Self>,
    ) -> AnyElement {
        let columns = layout.gutter;
        let viewport = layout.viewport.clone();
        let edit = preview.edit;
        let body = div().relative().flex_shrink_0().children(self.preview_wash(
            card,
            preview,
            layout,
            cx.global::<Theme>(),
            &m,
        ));
        let id = ElementId::NamedInteger(format!("diff-staged-{card}").into(), edit as u64);
        body.child(self.visible_lines(
            id,
            card,
            preview.lines.len(),
            m.diff_row,
            cx,
            move |this, rows, visible, cx| {
                let CardRows::Split(rows) = rows else {
                    return None;
                };
                let lines = &rows.preview(edit)?.lines;
                let theme = cx.global::<Theme>();
                let layout = CardColumns {
                    gutter: columns,
                    viewport: viewport.clone(),
                    old: highlights::Column::default(),
                    new: highlights::Column::default(),
                };
                let rows = visible
                    .map(|i| {
                        let side = &lines[i];
                        let first = i == 0;
                        let last = i + 1 == lines.len();
                        let text = layout.cell(
                            side,
                            super::reading::Row {
                                pane: super::reading::Pane::Index(edit),
                                line: i,
                            },
                            Some((
                                edit,
                                &[(0..expanded_text(&side.text).len(), Tone::Modified)],
                            )),
                            &this.options,
                            theme,
                            &m,
                        );
                        let r = rows.paired.len() + side.number;
                        let mark = Marker {
                            edit,
                            style: Mark::Line {
                                added: false,
                                first: false,
                                last,
                            },
                        };
                        let right = div()
                            .relative()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .child(
                                div()
                                    .absolute()
                                    .top_0()
                                    .bottom_0()
                                    .left(px(m.diff_wash_inset))
                                    .right(px(m.diff_wash_edge))
                                    .bg(theme.ghost_hovered)
                                    .when(first, |d| d.rounded_t(px(m.diff_wash_radius)))
                                    .when(last, |d| d.rounded_b(px(m.diff_wash_radius))),
                            )
                            .child(
                                div()
                                    .w(px(columns.new_end))
                                    .flex_shrink_0()
                                    .flex()
                                    .justify_end()
                                    .text_color(theme.line_number)
                                    .when(columns.numbers, |d| {
                                        d.child(SharedString::from(side.number.to_string()))
                                    }),
                            )
                            .child(text.ml(px(columns.text_start - columns.new_end)))
                            .child(this.index_bar(card, r, mark, theme, &m, cx));
                        this.text_row(card, r, None, &m, cx)
                            .child(div().flex_1())
                            .child(
                                div()
                                    .w(px(m.diff_separator))
                                    .flex_shrink_0()
                                    .bg(theme.background_primary),
                            )
                            .child(right)
                            .into_any_element()
                    })
                    .collect();
                Some(rows)
            },
        ))
        .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::super::{gutter, Skin};
    use super::*;
    use weep_git::{parse_patches, IndexDiff};

    fn patch(text: &str) -> FilePatch {
        parse_patches(format!("diff --git a/x b/x\n{text}").as_bytes())
            .pop()
            .unwrap()
    }

    #[test]
    fn the_index_can_be_the_only_readable_pane() {
        let diff = IndexDiff {
            unstaged: Some(patch("@@ -1 +0,0 @@\n-only in index\n")),
            ..IndexDiff::default()
        };
        let (mut rows, changes) =
            DiffView::split_rows(Some(""), Some(""), None, vec![], vec![], Skin::Fleet);
        gutter::mark_rows(&mut rows, &changes, &diff, Some(""), Some(""));
        assert_eq!(rows.panes, [super::super::reading::Pane::Index(0)]);
        assert!(rows.toggle_preview(0, diff.unstaged.as_ref().unwrap()));
        assert_eq!(
            rows.preview(0).unwrap().lines[0].text.as_str(),
            "only in index"
        );
    }

    #[test]
    fn deleted_index_lines_remain_available_between_distant_edits() {
        let head = "first\nb\nc\nd\ne\nf\ng\nh\ni\nj\nk\nl\nend";
        let disk = "other\nb\nc\nd\ne\nf\ng\nh\ni\nj\nk\nl\nend";
        let diff = IndexDiff {
            staged: Some(patch("@@ -7,0 +8 @@\n+hidden\n")),
            unstaged: Some(patch(
                "@@ -1 +1 @@\n-first\n+other\n@@ -8 +7,0 @@\n-hidden\n",
            )),
            ..IndexDiff::default()
        };
        let hunks = diff.combined_hunks(head, disk).unwrap();
        let (mut rows, changes) = DiffView::split_rows(
            Some(head),
            Some(disk),
            Some(&hunks),
            vec![],
            vec![],
            Skin::Fleet,
        );
        gutter::mark_rows(&mut rows, &changes, &diff, Some(disk), Some(disk));
        let patch = diff.unstaged.as_ref().unwrap();
        assert!(rows.toggle_preview(1, patch));
        let preview = &rows.previews[0];
        let DiffRow::Pair {
            new: Some(after), ..
        } = &rows.paired[preview.before]
        else {
            panic!()
        };
        assert_eq!(after.number, 8);
        assert_eq!(preview.lines[0].text.as_str(), "hidden");
        assert!(rows.paired.iter().any(|r| matches!(r, DiffRow::Fold(_))));
        let (mut dirty, changes) = DiffView::split_rows(
            Some(head),
            Some(disk),
            Some(&hunks),
            vec![],
            vec![],
            Skin::Fleet,
        );
        gutter::mark_rows(&mut dirty, &changes, &diff, Some(disk), Some("not saved"));
        assert!(!dirty.toggle_preview(1, patch));
    }

    #[test]
    fn preview_follows_both_lines_of_an_edit_split_by_alignment() {
        let head = "a 0\nX\nb 0\n";
        let disk = "a 2\nb 2\n";
        let diff = IndexDiff {
            staged: Some(patch("@@ -1,3 +1,2 @@\n-a 0\n-X\n-b 0\n+a 1\n+b 1\n")),
            unstaged: Some(patch("@@ -1,2 +1,2 @@\n-a 1\n-b 1\n+a 2\n+b 2\n")),
            ..IndexDiff::default()
        };
        let hunks = diff.combined_hunks(head, disk).unwrap();
        let (mut rows, changes) = DiffView::split_rows(
            Some(head),
            Some(disk),
            Some(&hunks),
            vec![],
            vec![],
            Skin::Fleet,
        );
        gutter::mark_rows(&mut rows, &changes, &diff, Some(disk), Some(disk));
        let edit_at = |row: usize, number| {
            let DiffRow::Pair {
                new: Some(line),
                marker: Some(marker),
                look: Some(look),
                ..
            } = &rows.paired[row]
            else {
                panic!()
            };
            assert_eq!(line.number, number);
            assert_eq!(look.tone, Tone::Modified);
            assert!(!look.last_new);
            assert_eq!(
                marker.style,
                Mark::Line {
                    added: false,
                    first: number == 1,
                    last: number == 2,
                }
            );
            assert!(marker.opens());
            marker.edit
        };
        let first = edit_at(0, 1);
        let last = edit_at(2, 2);
        let patch = diff.unstaged.as_ref().unwrap();
        assert!(rows.toggle_preview(first, patch));
        let preview = &rows.previews[0];
        assert_eq!(preview.before, 3);
        let text = preview
            .lines
            .iter()
            .map(|line| (line.number, line.text.as_str()))
            .collect::<Vec<_>>();
        assert_eq!(text, [(1, "a 1"), (2, "b 1")]);
        assert!(rows.toggle_preview(last, patch));
        assert!(rows.previews.is_empty());
    }

    #[test]
    fn inserted_rows_are_index_text_not_actions_or_working_lines() {
        let head = "pear\npair\nadd\nsky\nbright\nlast\n";
        let disk = "pear\nfine\nlast\n";
        let diff = IndexDiff {
            staged: Some(patch("@@ -2 +1,0 @@\n-pair\n")),
            unstaged: Some(patch("@@ -2,3 +2 @@\n-add\n-sky\n-bright\n+fine\n")),
            ..IndexDiff::default()
        };
        let hunks = diff.combined_hunks(head, disk).unwrap();
        let (mut rows, changes) = DiffView::split_rows(
            Some(head),
            Some(disk),
            Some(&hunks),
            vec![],
            vec![],
            Skin::Fleet,
        );
        gutter::mark_rows(&mut rows, &changes, &diff, Some(disk), Some(disk));
        let n = rows.paired.len();
        let patch = diff.unstaged.as_ref().unwrap();
        assert!(rows.toggle_preview(0, patch));
        let preview = &rows.previews[0];
        assert_eq!(preview.before, 2);
        let text = preview
            .lines
            .iter()
            .map(|line| (line.number, line.text.as_str()))
            .collect::<Vec<_>>();
        assert_eq!(text, [(2, "add"), (3, "sky"), (4, "bright")]);
        assert_eq!(rows.paired.len(), n);
        assert!(rows.toggle_preview(0, patch));
        assert!(rows.previews.is_empty());
        assert!(!rows.toggle_preview(1, patch));
    }
}
