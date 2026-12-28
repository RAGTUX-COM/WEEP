use super::{
    gutter, has_final_line, CardRows, DiffRow, DiffView, DiffViewEvent, Line, RowLook, Side, Tone,
};
use crate::actions::Cancel;
use crate::document::Document;
use crate::editor::{follow_in, EditorEvent, EditorView, Embed};
use crate::skin::Cell;
use crate::theme::{Metrics, Theme};
use gpui::{
    div, prelude::*, px, AnyElement, App, Context, ElementId, Entity, Focusable, ScrollHandle,
    Subscription, Window,
};
use weep_git::Change;
use weep_syntax::Language;

pub(super) fn source<'a>(old: Option<&'a str>, new: Option<&'a str>) -> Option<(Tone, &'a str)> {
    match (old, new) {
        (None, Some(text)) => Some((Tone::Added, text)),
        (Some(text), None) => Some((Tone::Deleted, text)),
        _ => None,
    }
}

pub(super) fn changes(tone: Tone, text: &str) -> Vec<Change> {
    let len = text.lines().count();
    if len == 0 {
        return Vec::new();
    }
    vec![Change {
        old: 0..if tone == Tone::Deleted { len } else { 0 },
        new: 0..if tone == Tone::Added { len } else { 0 },
    }]
}

pub(super) struct File {
    pub tone: Tone,
    pub len: usize,
    pub frame: gpui::FocusHandle,
    editor: Entity<EditorView>,
    _subscription: Subscription,
}

impl File {
    pub(super) fn new(
        tone: Tone,
        text: &str,
        language: Option<Language>,
        cx: &mut Context<DiffView>,
    ) -> Self {
        let document = cx.new(|cx| {
            let settings = &cx.global::<crate::settings::AppSettings>().settings;
            let mut doc = Document::new(None, text, settings);
            doc.language = language;
            doc
        });
        let len = document.read(cx).buffer.line_count() - usize::from(has_final_line(text));
        let editor = cx.new(|cx| {
            let mut view = EditorView::new(document, cx);
            view.bare = true;
            view.read_only = true;
            view
        });
        let subscription =
            cx.subscribe(&editor, |_, editor, event: &EditorEvent, cx| match event {
                EditorEvent::ContextMenu(position) => {
                    let text = editor.update(cx, |view, cx| view.selected_or_line(cx));
                    cx.emit(DiffViewEvent::ContextMenu {
                        position: *position,
                        text,
                    });
                }
                EditorEvent::Copied(text) => cx.emit(DiffViewEvent::Copied(text.clone())),
                _ => {}
            });
        Self {
            tone,
            len,
            frame: cx.focus_handle(),
            editor,
            _subscription: subscription,
        }
    }

    pub(super) fn matches(
        &self,
        tone: Tone,
        text: &str,
        language: Option<Language>,
        cx: &App,
    ) -> bool {
        let doc = self.editor.read(cx).document.read(cx);
        self.tone == tone
            && doc.language == language
            && doc.buffer.rope() == weep_text::normalise_endings(text).as_ref()
    }

    fn line_count(&self, cx: &App) -> usize {
        self.editor.read(cx).document.read(cx).buffer.line_count()
    }

    pub(super) fn focused(&self, window: &Window, cx: &App) -> bool {
        self.editor.focus_handle(cx).is_focused(window)
    }

    pub(super) fn prepare(&self, m: &Metrics, advance: f32, scroll: &ScrollHandle, cx: &mut App) {
        let number_right = gutter::file_number_width(m, self.line_count(cx), advance);
        let embed = Embed {
            number_right,
            text_x: number_right + m.diff_file_number_gap,
            fillers: vec![],
        };
        self.editor
            .update(cx, |editor, cx| editor.set_embed(Some(embed), cx));
        if let Some((top, bottom)) = self.editor.read(cx).take_embed_reveal() {
            follow_in(
                scroll,
                top - px(m.diff_card_header + m.diff_strip),
                bottom,
                px(m.diff_row),
            );
        }
    }

    fn tui_rows(&self, rows: std::ops::Range<usize>, cx: &mut App) -> Vec<DiffRow> {
        if self.len == 0 {
            return vec![];
        }
        let document = self.editor.read(cx).document.clone();
        document.update(cx, |doc, cx| {
            doc.schedule_parse(cx);
            let start = doc.buffer.line_to_byte(rows.start);
            let end = if rows.end == doc.buffer.line_count() {
                doc.buffer.rope().len_bytes()
            } else {
                doc.buffer.line_to_byte(rows.end)
            };
            let spans = doc.spans_of(start..end);
            rows.map(|row| {
                let start = doc.buffer.line_to_byte(row);
                let text = doc.buffer.line(row);
                let line = Line {
                    start,
                    text: &text,
                    end: start + text.len(),
                };
                let side = Side::new(&line, &spans, row);
                let (old, new) = if self.tone == Tone::Deleted {
                    (Some(side), None)
                } else {
                    (None, Some(side))
                };
                DiffRow::Pair {
                    old,
                    new,
                    changed: true,
                    hunk: (row == 0).then_some(0),
                    marker: None,
                    look: Some(RowLook {
                        change: 0,
                        tone: self.tone,
                        first: row == 0,
                        last_old: row + 1 == self.len,
                        last_new: row + 1 == self.len,
                        old_words: vec![],
                        new_words: vec![],
                    }),
                }
            })
            .collect()
        })
    }
}

impl DiffView {
    pub(super) fn single_file(
        &self,
        card: usize,
        file: &File,
        window: &Window,
        theme: &Theme,
        m: &Metrics,
        cx: &Context<Self>,
    ) -> AnyElement {
        let frame = file.frame.clone();
        let focused = file.focused(window, cx);
        let editor = file.editor.clone();
        let ring = frame.is_focused(window);
        let generation = self.load_generation;
        let view = cx.entity();
        div()
            .relative()
            .h(px(m.diff_row * file.line_count(cx) as f32))
            .flex_shrink_0()
            .bg(file.tone.wash(theme))
            .capture_any_mouse_down(move |_, _, cx| {
                view.update(cx, |this, cx| {
                    if this.load_generation == generation {
                        this.pending_expand = None;
                        this.cursor = Some(card);
                        this.docs.current = None;
                        cx.notify();
                    }
                });
            })
            .capture_action(move |_: &Cancel, window, cx| {
                let selections = editor.update(cx, |e, cx| e.selection_ranges(cx));
                if matches!(&selections[..], [range] if range.is_empty()) {
                    window.focus(&frame, cx);
                    cx.stop_propagation();
                }
            })
            .map(|body| {
                let focus = file.editor.focus_handle(cx);
                crate::focus_cycle::stop(body, &file.frame, move |window, cx| {
                    window.focus(&focus, cx)
                })
            })
            .child(file.editor.clone())
            .when(focused || ring, |d| {
                d.child(
                    theme
                        .ui_text(div())
                        .absolute()
                        .bottom_0()
                        .right_0()
                        .px(px(m.popup_row_pad_x))
                        .line_height(px(m.diff_row * 0.75))
                        .bg(theme.icon_blue)
                        .text_color(theme.button_primary_text)
                        .rounded_tl(px(m.diff_card_radius))
                        .whitespace_nowrap()
                        .child(if focused {
                            "Press Escape to unfocus Diff"
                        } else {
                            "Press Enter to focus Diff"
                        }),
                )
            })
            .into_any_element()
    }

    pub(super) fn tui_file(
        &self,
        ix: usize,
        file: &File,
        left: usize,
        right: usize,
        cell: Cell,
        cx: &Context<Self>,
    ) -> AnyElement {
        let id = ElementId::NamedInteger("tui-single-file".into(), ix as u64);
        self.visible_lines(
            id,
            ix,
            file.len.max(1),
            cell.h,
            cx,
            move |this, rows, visible, cx| {
                let CardRows::File(file) = rows else {
                    return None;
                };
                let digits = (file.len.max(1).ilog10() as usize + 1).max(3);
                let start = visible.start;
                let rows = file.tui_rows(visible, cx);
                Some(
                    rows.iter()
                        .enumerate()
                        .map(|(r, row)| {
                            this.tui_row(
                                ix,
                                r + start,
                                row,
                                left,
                                right,
                                digits,
                                cell,
                                cx.global::<Theme>(),
                                cx,
                            )
                        })
                        .collect(),
                )
            },
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use weep_git::{changes_from_ops, LineOp};

    #[test]
    fn a_single_file_numbers_the_last_line_without_staging_it() {
        for (text, visible, count) in [
            ("", 1, 0),
            ("one", 1, 1),
            ("one\n", 2, 1),
            ("one\r\ntwo\r\n", 3, 2),
            ("\n\n", 3, 2),
            ("one\u{2028}two\n", 3, 1),
        ] {
            for added in [true, false] {
                let (tone, shown) =
                    source((!added).then_some(text), added.then_some(text)).unwrap();
                let buffer = weep_text::Buffer::new(shown);
                assert_eq!(buffer.line_count(), visible);
                let ops = (0..count)
                    .map(|i| {
                        if added {
                            LineOp::Add(i)
                        } else {
                            LineOp::Remove(i)
                        }
                    })
                    .collect::<Vec<_>>();
                assert_eq!(changes(tone, text), changes_from_ops(&ops));
            }
        }
        assert!(source(Some(""), Some("one\n")).is_none());
        assert!(source(Some("one\n"), Some("")).is_none());
        assert!(source(None, None).is_none());
    }
}
