use super::{
    columns::Viewport, CardRows, DiffRow, DiffView, DiffViewEvent, Metrics, Side, SplitRows,
};
use crate::{actions::*, editor::DisplayLine};
use gpui::{
    prelude::*, px, App, ClipboardItem, Context, Div, FocusHandle, Focusable, MouseButton,
    MouseDownEvent, Pixels, Point, Window,
};
use std::{borrow::Cow, ops::Range, rc::Rc};
use weep_text::TextEditor;

mod find;
mod geometry;
mod keyboard;
mod pointer;
pub(super) use find::Finder;
pub(super) use geometry::Screen;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Pane {
    Old,
    New,
    Index(usize),
}

impl Pane {
    pub(super) fn files(old: Option<&str>, new: Option<&str>) -> Vec<Self> {
        [(Self::Old, old), (Self::New, new)]
            .into_iter()
            .filter_map(|(pane, text)| (!text?.is_empty()).then_some(pane))
            .collect()
    }

    fn in_file(self) -> bool {
        !matches!(self, Self::Index(_))
    }

    pub fn right(self) -> bool {
        self != Self::Old
    }

    fn side<'a>(self, old: &'a Option<Side>, new: &'a Option<Side>) -> Option<&'a Side> {
        match self {
            Self::Old => old.as_ref(),
            Self::New => new.as_ref(),
            Self::Index(_) => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Row {
    pub pane: Pane,
    pub line: usize,
}

impl SplitRows {
    pub(super) fn keep_view(
        &mut self,
        prior: &Self,
        target: Option<(Pane, Range<usize>)>,
        same_old: bool,
        same_new: bool,
    ) {
        let keep = match target.as_ref().map(|(pane, _)| *pane) {
            Some(Pane::Old) => same_old,
            Some(Pane::New) => same_new,
            Some(Pane::Index(_)) => false,
            None => same_old && same_new,
        };
        if !keep {
            return;
        }
        self.keep_open(prior);
        self.viewport = prior.viewport.clone();
        self.viewport.reset_widths();
        if let Some((pane, lines)) = target.filter(|_| !same_old || !same_new) {
            self.reveal_rows(pane, lines);
        }
    }

    fn source(&self, pane: Pane) -> Option<Cow<'_, str>> {
        if let Pane::Index(edit) = pane {
            let preview = self.preview(edit)?;
            return Some(join(&preview.lines).into());
        }
        if let Some(lines) = self.context.as_deref() {
            return Some(Cow::Borrowed(if pane == Pane::Old {
                &lines.old.text
            } else {
                &lines.new.text
            }));
        }
        Some(
            join(self.paired.iter().filter_map(|row| match row {
                DiffRow::Pair { old, new, .. } => pane.side(old, new),
                DiffRow::Fold(_) => None,
            }))
            .into(),
        )
    }

    fn reveal_rows(&mut self, pane: Pane, lines: Range<usize>) -> Option<usize> {
        if lines.len() > 1 && pane.in_file() {
            for row in &mut self.paired {
                if let DiffRow::Fold(fold) = row {
                    let start = if pane.right() { fold.new } else { fold.old };
                    fold.open |=
                        fold.len != 0 && start < lines.end && lines.start < start + fold.len;
                }
            }
        }
        let row = |line| Row { pane, line };
        let (first, change) = self.reveal_line(row(lines.start))?;
        let last = if lines.len() == 1 {
            first
        } else {
            self.reveal_line(row(lines.end - 1))?.0
        };
        self.viewport.reveal.set(Some(first..last + 1));
        change
    }

    fn reveal_line(&mut self, row: Row) -> Option<(usize, Option<usize>)> {
        let mut y = 0;
        let mut previews = self.previews.iter().peekable();
        for i in 0..=self.paired.len() {
            while let Some(p) = previews.next_if(|p| p.before == i) {
                if row.pane == Pane::Index(p.edit) {
                    return (row.line < p.lines.len()).then_some((y + row.line, None));
                }
                y += p.lines.len();
            }
            match self.paired.get_mut(i)? {
                DiffRow::Pair {
                    old,
                    new,
                    changed,
                    look,
                    ..
                } => {
                    if row
                        .pane
                        .side(old, new)
                        .is_some_and(|s| s.number == row.line + 1)
                    {
                        let change = look.as_ref().filter(|_| *changed).map(|l| l.change);
                        return Some((y, change));
                    }
                    y += 1;
                }
                DiffRow::Fold(fold) => {
                    let start = if row.pane.right() { fold.new } else { fold.old };
                    if row.pane.in_file() && (start..start + fold.len).contains(&row.line) {
                        fold.open = true;
                        return Some((y + row.line - start, None));
                    }
                    y += if fold.open { fold.len } else { 1 };
                }
            }
        }
        None
    }
}

fn join<'a>(lines: impl IntoIterator<Item = &'a Side>) -> String {
    lines
        .into_iter()
        .map(|line| line.text.as_ref())
        .collect::<Vec<&str>>()
        .join("\n")
}

pub(super) struct Reader {
    key: String,
    pane: Pane,
    viewport: Rc<Viewport>,
    focus: FocusHandle,
    text: TextEditor,
    drag: Option<pointer::Drag>,
}

impl Reader {
    fn new(key: &str, pane: Pane, rows: &SplitRows, cx: &mut App) -> Option<Self> {
        Some(Self {
            key: key.to_owned(),
            pane,
            viewport: rows.viewport.clone(),
            focus: cx.focus_handle(),
            text: TextEditor::new(&rows.source(pane)?),
            drag: None,
        })
    }

    pub(super) fn focused(&self, rows: &SplitRows, window: &Window) -> bool {
        self.owns(rows) && self.focus.is_focused(window)
    }

    fn owns(&self, rows: &SplitRows) -> bool {
        Rc::ptr_eq(&self.viewport, &rows.viewport)
            && match self.pane {
                Pane::Index(edit) => rows.preview(edit).is_some(),
                _ => true,
            }
    }

    pub(super) fn target_for_refresh(
        &mut self,
        prior: &SplitRows,
        find: &Finder,
    ) -> Option<(Pane, Range<usize>)> {
        if !self.owns(prior) {
            return None;
        }
        self.drag = None;
        Some((self.pane, self.lines_to_reveal(find)))
    }

    fn row(&self) -> Row {
        Row {
            pane: self.pane,
            line: self.text.cursor_point().row,
        }
    }
}

impl DiffView {
    fn cursor_rows(&self) -> Option<&CardRows> {
        self.rows.get(&self.sources.get(self.cursor?)?.key)
    }

    fn reader_for_pane(&mut self, pane: Pane, cx: &mut App) -> Option<Reader> {
        if let Pane::Index(edit) = pane {
            if matches!(self.cursor_rows(), Some(CardRows::Split(r)) if r.preview(edit).is_none()) {
                self.toggle_index(self.cursor?, edit)?;
            }
        }
        let CardRows::Split(rows) = self.cursor_rows()? else {
            return None;
        };
        Reader::new(&self.sources[self.cursor?].key, pane, rows, cx)
    }

    fn text_focus(&self, cx: &App) -> Option<FocusHandle> {
        let key = &self.sources.get(self.cursor?)?.key;
        if super::Skin::current(cx) == super::Skin::Tui || !self.expanded.contains(key) {
            return None;
        }
        match self.rows.get(key)? {
            CardRows::File(file) => Some(file.editor.focus_handle(cx)),
            CardRows::Split(rows) => self
                .reading
                .as_ref()
                .filter(|r| &r.key == key && r.owns(rows))
                .map(|r| r.focus.clone()),
        }
    }

    pub(crate) fn tab_focus(&self, cx: &App) -> FocusHandle {
        let text = self.text_focus(cx);
        let query = self.find.query_focus(text.as_ref(), cx);
        text.into_iter()
            .chain(query)
            .find(|focus| Some(focus.downgrade()) == self.last_text_focus)
            .unwrap_or_else(|| self.focus_handle.clone())
    }

    pub(super) fn check_reader(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.text_focus(cx);
        if let Some(reader) = self.reading.take_if(|r| Some(&r.focus) != text.as_ref()) {
            if reader.focus.is_focused(window) {
                self.focus_handle.focus(window, cx);
            }
        }
        let query = self.find.query_focus(text.as_ref(), cx);
        let focused = text.iter().chain(&query).find(|f| f.is_focused(window));
        if let Some(focus) = focused {
            self.last_text_focus = Some(focus.downgrade());
        } else if text.is_none() || self.focus_handle.contains_focused(window, cx) {
            self.last_text_focus = None;
        }
    }

    pub(super) fn read_row(
        &mut self,
        card: usize,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(source) = self.sources.get(card) else {
            return;
        };
        let key = &source.key;
        let Some(CardRows::Split(rows)) = self.rows.get(key) else {
            return;
        };
        let hit = rows.viewport.screen.borrow().at(event.position);
        let Some((hit, selected)) = hit else {
            if event.button == MouseButton::Left {
                self.focus_handle.focus(window, cx);
            }
            return;
        };
        let same = self
            .reading
            .as_ref()
            .is_some_and(|r| r.owns(rows) && r.pane == hit.row.pane);
        if !same {
            self.reading = Reader::new(key, hit.row.pane, rows, cx);
        }
        let Some(reader) = self.reading.as_mut() else {
            return;
        };
        let at = hit.offset(&reader.text);
        reader.focus.focus(window, cx);
        if event.button == MouseButton::Right {
            reader.drag = None;
            if !same || !selected {
                reader.text.set_cursor(at);
            }
            cx.emit(DiffViewEvent::ContextMenu {
                position: event.position,
                text: reader.text.selected_or_line(),
            });
        } else {
            reader.press(at, event.click_count, same && event.modifiers.shift);
        }
        if !reader.text.selection().is_empty() {
            self.docs.current = None;
        }
        cx.stop_propagation();
    }

    fn move_reader(
        &mut self,
        command: impl FnOnce(&mut TextEditor, usize),
        cx: &mut Context<Self>,
    ) {
        let Some(reader) = &mut self.reading else {
            return;
        };
        let Some(CardRows::Split(rows)) = self.rows.get_mut(&reader.key) else {
            return;
        };
        if !reader.owns(rows) {
            return;
        }
        reader.drag = None;
        let page = reader.viewport.screen.borrow().page();
        command(&mut reader.text, page);
        let change = rows.reveal_rows(reader.pane, reader.lines_to_reveal(&self.find));
        self.docs.current = self
            .cursor
            .filter(|&i| self.sources.get(i).is_some_and(|s| s.key == reader.key))
            .zip(change.filter(|_| reader.text.selection().is_empty()));
        cx.notify();
    }

    pub(super) fn text_keys(&self, body: Div, rows: &SplitRows, cx: &Context<Self>) -> Div {
        let Some(reader) = self.reading.as_ref().filter(|r| r.owns(rows)) else {
            return body;
        };
        let mut body = body
            .track_focus(&reader.focus)
            .key_context("DiffText")
            .on_action(cx.listener(|this, _: &Copy, _, cx| {
                if let Some(reader) = &this.reading {
                    let text = reader.text.selected_or_line();
                    cx.write_to_clipboard(ClipboardItem::new_string(text.clone()));
                    cx.emit(DiffViewEvent::Copied(text));
                }
            }))
            .on_action(cx.listener(|this, _: &Cancel, window, cx| this.leave_text(window, cx)))
            .on_action(cx.listener(|this, _: &super::FocusNext, window, cx| {
                this.step_text(true, window, cx)
            }))
            .on_action(cx.listener(|this, _: &super::FocusPrev, window, cx| {
                this.step_text(false, window, cx)
            }))
            .on_action(cx.listener(|this, _: &SelectAll, _, cx| {
                this.move_reader(|text, _| text.select_all(), cx);
            }))
            .children(self.drag_listener(reader, cx));
        macro_rules! motion {
            ($plain:ty, $select:ty, $method:ident $(, $up:expr)?) => {
                body = body
                    .on_action(cx.listener(|this, _: &$plain, _, cx| {
                        this.move_reader(|text, _page| text.$method($(_page, $up,)? false), cx);
                    }))
                    .on_action(cx.listener(|this, _: &$select, _, cx| {
                        this.move_reader(|text, _page| text.$method($(_page, $up,)? true), cx);
                    }));
            };
        }
        motion!(MoveLeft, SelectLeft, move_left);
        motion!(MoveRight, SelectRight, move_right);
        motion!(MoveUp, SelectUp, move_up);
        motion!(MoveDown, SelectDown, move_down);
        motion!(Home, SelectHome, move_line_start);
        motion!(End, SelectEnd, move_line_end);
        motion!(PageUp, SelectPageUp, move_page, true);
        motion!(PageDown, SelectPageDown, move_page, false);
        motion!(DocStart, SelectDocStart, move_doc_start);
        motion!(DocEnd, SelectDocEnd, move_doc_end);
        motion!(WordLeft, SelectWordLeft, move_word_left);
        motion!(WordRight, SelectWordRight, move_word_right);
        body
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::skin::Skin;

    pub(super) fn rows(a: &str, b: &str) -> SplitRows {
        DiffView::split_rows(Some(a), Some(b), None, vec![], vec![], Skin::Fleet).0
    }

    #[test]
    fn a_refresh_follows_the_unchanged_pane_into_a_new_fold() {
        let text: String = (0..60).map(|i| format!("row {i}\n")).collect();
        let before = text.replace("row 47\n", "changed\n");
        let after = format!("inserted\n{text}");
        for pane in [Pane::Old, Pane::New] {
            let pair = |other: &str| match pane {
                Pane::Old => rows(&text, other),
                _ => rows(other, &text),
            };
            let prior = pair(&before);
            prior.viewport.offset.set(px(120.));
            prior.viewport.reveal.set(Some(4..5));
            let cursor = Some((pane, 47..48));
            let mut next = pair(&after);
            next.keep_view(&prior, cursor, pane == Pane::Old, pane == Pane::New);
            assert!(Rc::ptr_eq(&next.viewport, &prior.viewport));
            assert_eq!(next.viewport.offset.get(), px(120.));
            assert_eq!(next.viewport.reveal.take(), Some(48..49));
            assert_eq!(super::super::fold::height(&next.paired), 62);
        }
    }

    #[test]
    fn a_changed_pane_or_an_index_preview_loses_its_reader_on_refresh() {
        let prior = rows("old", "new");
        for (pane, old, new) in [
            (Pane::Old, "changed", "new"),
            (Pane::New, "old", "changed"),
            (Pane::Index(0), "old", "new"),
        ] {
            let mut next = rows(old, new);
            next.keep_view(&prior, Some((pane, 0..1)), old == "old", new == "new");
            assert!(!Rc::ptr_eq(&next.viewport, &prior.viewport));
        }
    }

    #[test]
    fn copy_uses_the_source_even_when_a_line_has_no_partner() {
        let a = "price = 15;\n\tfruits = ['🍐'];\ntotal";
        let b = "price = 29;\nfee = 1;\n\tfruits = ['🍏'];\ntotal\n";
        let mut rows = rows(a, b);
        assert_eq!(rows.source(Pane::Old).unwrap(), a);
        assert_eq!(rows.source(Pane::New).unwrap(), b);
        let mut old = TextEditor::new(&rows.source(Pane::Old).unwrap());
        old.move_down(true);
        assert_eq!(old.selected_text(), "price = 15;\n");
        let on_screen = rows.reveal_line(Row {
            pane: Pane::Old,
            line: old.cursor_point().row,
        });
        assert_eq!(on_screen.map(|p| p.0), Some(2));
        assert_eq!(
            rows.reveal_line(Row {
                pane: Pane::New,
                line: 2
            }),
            on_screen
        );
    }

    #[test]
    fn reading_across_a_collapsed_run_keeps_hidden_text_and_reveals_only_the_target() {
        let a: String = (0..90).map(|i| format!("row {i}\n")).collect();
        let b = a.replace("row 36\n", "new row\n");
        let mut rows = rows(&a, &b);
        let open = |r: &SplitRows| {
            r.paired
                .iter()
                .filter(|row| matches!(row, DiffRow::Fold(f) if f.open))
                .count()
        };
        assert_eq!(open(&rows), 0);
        let text = TextEditor::new(&rows.source(Pane::New).unwrap());
        assert_eq!(text.text(), b);
        let at = |line| Row {
            pane: Pane::New,
            line,
        };
        let y = rows.reveal_line(at(36)).unwrap().0;
        assert_eq!(open(&rows), 0);
        assert_eq!(rows.reveal_line(at(19)), Some((19, None)));
        assert_eq!(rows.reveal_line(at(36)).unwrap().0, 36);
        assert!(y < 36);
        assert_eq!(open(&rows), 1);
    }

    #[test]
    fn text_keeps_empty_lines_and_the_original_final_break() {
        for a in ["", "a", "\n", "a\n", "a\r\n", "a\n\n", "\na\n"] {
            for b in ["", "a", "b", "b\n", "\n", "a\n", "b\n\n", "a\n\nb"] {
                let rows = rows(a, b);
                for (pane, expected) in [(Pane::Old, a), (Pane::New, b)] {
                    let text = TextEditor::new(&rows.source(pane).unwrap());
                    assert_eq!(
                        text.text(),
                        expected.replace("\r\n", "\n"),
                        "{pane:?} {a:?} {b:?}"
                    );
                }
            }
        }
    }
}
