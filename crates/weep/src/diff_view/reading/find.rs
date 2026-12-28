use super::{CardRows, DiffView, Pane, Reader, SplitRows};
use crate::{
    actions::{Cancel, Find, NextOccurrence, PrevOccurrence, Replace, ReplaceAll, ReplaceOne},
    editor::{EditorView, SearchMatches},
    find::{match_at, next_match, search_buffer, FindBar, FindBarEvent},
    settings::AppSettings,
    skin::Skin,
};
use gpui::{div, prelude::*, px, App, Context, Div, Entity, FocusHandle, Focusable, Window};
use std::{ops::Range, rc::Rc};
use weep_text::{search::Query, Buffer};

#[derive(Default)]
pub(in super::super) struct Finder {
    bar: Option<Entity<FindBar>>,
    pending: Option<String>,
    session: Option<Session>,
}

enum Source {
    Reader(FocusHandle),
    File(Entity<EditorView>),
}

impl Source {
    fn focus(&self, cx: &App) -> FocusHandle {
        match self {
            Self::Reader(focus) => focus.clone(),
            Self::File(editor) => editor.focus_handle(cx),
        }
    }

    fn current(&self, view: &DiffView) -> bool {
        match (self, view.cursor_rows()) {
            (Self::Reader(focus), Some(CardRows::Split(rows))) => view
                .reading
                .as_ref()
                .is_some_and(|r| r.focus == *focus && r.owns(rows)),
            (Self::File(editor), Some(CardRows::File(file))) => file.editor == *editor,
            _ => false,
        }
    }
}

struct Session {
    source: Source,
    hits: Matches,
}

#[derive(Clone)]
pub(super) struct Matches {
    pub buffer: Rc<Buffer>,
    origin: Range<usize>,
    pub ranges: SearchMatches,
    current: Option<usize>,
    opening: bool,
}

impl Matches {
    fn new(buffer: &Buffer, origin: Range<usize>) -> Self {
        Self {
            buffer: Rc::new(buffer.clone()),
            origin,
            ranges: Rc::default(),
            current: None,
            opening: true,
        }
    }

    fn seed(&self) -> Option<String> {
        let row = self.buffer.offset_to_point(self.origin.start).row;
        let end = self.buffer.line_to_char(row) + self.buffer.line_len(row);
        let first = self.origin.start..self.origin.end.min(end);
        (!first.is_empty()).then(|| self.buffer.slice(first))
    }

    fn search(&mut self, query: Result<Query, String>) -> Option<String> {
        let (matches, error) = search_buffer(&self.buffer, query);
        self.current = self
            .selected()
            .and_then(|hit| match_at(&matches, &hit, true).filter(|&i| matches[i] == hit))
            .or_else(|| match_at(&matches, &self.origin, self.opening));
        self.ranges = matches;
        self.opening = false;
        error
    }

    fn step_from(&mut self, selection: Range<usize>, forward: bool) {
        let current = match_at(&self.ranges, &selection, true);
        self.current = next_match(&self.ranges, current, selection.start, forward);
    }

    fn selected(&self) -> Option<Range<usize>> {
        self.current.map(|i| self.ranges[i].clone())
    }

    fn selected_lines(&self, selection: Range<usize>) -> Option<Range<usize>> {
        if selection.is_empty() || self.selected()? != selection {
            return None;
        }
        let line = |offset| self.buffer.offset_to_point(offset).row;
        Some(line(selection.start)..line(selection.end - 1) + 1)
    }
}

impl SplitRows {
    fn search_pane(&self) -> Option<Pane> {
        if self.panes.contains(&Pane::New) {
            Some(Pane::New)
        } else {
            self.panes.first().copied()
        }
    }
}

impl Reader {
    pub(super) fn lines_to_reveal(&self, find: &Finder) -> Range<usize> {
        let matched = find.session.as_ref().and_then(|s| match &s.source {
            Source::Reader(focus) if *focus == self.focus => {
                s.hits.selected_lines(self.text.selection().range())
            }
            _ => None,
        });
        matched.unwrap_or_else(|| {
            let line = self.row().line;
            line..line + 1
        })
    }
}

impl Finder {
    pub(super) fn query_focus(&self, text: Option<&FocusHandle>, cx: &App) -> Option<FocusHandle> {
        let bar = self.bar.as_ref()?.read(cx);
        let source = &self.session.as_ref()?.source;
        (bar.is_open() && text == Some(&source.focus(cx))).then(|| bar.find.focus_handle(cx))
    }

    pub(in super::super) fn focused(&self, window: &Window, cx: &App) -> bool {
        self.bar
            .as_ref()
            .is_some_and(|bar| bar.read(cx).is_focused(window, cx))
    }

    fn clear_highlights(&mut self, cx: &mut App) {
        self.pending = None;
        if let Some(Session {
            source: Source::File(editor),
            ..
        }) = &self.session
        {
            editor.update(cx, |e, cx| e.set_search(None, cx));
        }
    }

    fn active(&self, cx: &App) -> Option<&Session> {
        self.session
            .as_ref()
            .filter(|_| self.bar.as_ref().is_some_and(|b| b.read(cx).is_open()))
    }

    pub(super) fn highlights(&self, reader: &Reader, cx: &App) -> Option<Matches> {
        let session = self.active(cx)?;
        let Source::Reader(focus) = &session.source else {
            return None;
        };
        (*focus == reader.focus && !session.hits.ranges.is_empty()).then(|| session.hits.clone())
    }
}

impl DiffView {
    pub(in super::super) fn search_hint(&self, cx: &App) -> Option<&'static str> {
        let session = self.find.active(cx)?;
        if !matches!(session.source, Source::Reader(_)) {
            return None;
        }
        Some(match self.reading.as_ref()?.pane {
            Pane::Old => "Find on left",
            Pane::New => "Find on right",
            Pane::Index(_) => "Find in staged lines",
        })
    }

    pub(in super::super) fn find_actions(&self, cx: &Context<Self>) -> Div {
        let root = div()
            .on_action(|_: &Replace, _, _| {})
            .on_action(|_: &ReplaceOne, _, _| {})
            .on_action(|_: &ReplaceAll, _, _| {});
        if Skin::current(cx) == Skin::Tui {
            return root;
        }
        root.on_action(cx.listener(|this, _: &Find, window, cx| this.open_find(window, cx)))
            .on_action(
                cx.listener(|this, _: &NextOccurrence, window, cx| {
                    this.step_find(true, window, cx)
                }),
            )
            .on_action(
                cx.listener(|this, _: &PrevOccurrence, window, cx| {
                    this.step_find(false, window, cx)
                }),
            )
            .capture_action(cx.listener(|this, _: &Cancel, _, cx| {
                let Some(bar) = &this.find.bar else { return };
                if bar.read(cx).is_open() {
                    bar.update(cx, FindBar::close);
                    cx.stop_propagation();
                }
            }))
    }

    fn find_session(&mut self, cx: &mut Context<Self>) -> Option<Session> {
        let card = self.cursor?;
        let (source, hits) = match self.cursor_rows()? {
            CardRows::File(file) => {
                let editor = &file.editor;
                let selection = editor.update(cx, |e, cx| e.selection_range(cx));
                let buffer = &editor.read(cx).document.read(cx).buffer;
                (
                    Source::File(editor.clone()),
                    Matches::new(buffer, selection),
                )
            }
            CardRows::Split(rows) => {
                if !self.reading.as_ref().is_some_and(|r| r.owns(rows)) {
                    self.reading = Some(self.reader_for_pane(rows.search_pane()?, cx)?);
                }
                let reader = self.reading.as_ref()?;
                (
                    Source::Reader(reader.focus.clone()),
                    Matches::new(&reader.text.buffer, reader.text.selection().range()),
                )
            }
        };
        self.enter_card(card, None);
        Some(Session { source, hits })
    }

    fn open_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(bar) = self
            .find
            .bar
            .as_ref()
            .filter(|b| b.read(cx).is_focused(window, cx))
        {
            let field = bar.read(cx).find.clone();
            field.update(cx, |f, cx| f.select_all(cx));
            field.focus_handle(cx).focus(window, cx);
            return;
        }
        let Some(card) = self.cursor else { return };
        let Some(source) = self.sources.get(card) else {
            return;
        };
        if Self::is_conflict(source) || self.read_error(card).is_some() {
            return;
        }
        let key = source.key.clone();
        if !self.expanded.contains(&key) {
            self.toggle_expanded(key.clone(), cx);
        }
        self.find.clear_highlights(cx);
        self.find.session = self.find_session(cx);
        let mut seed = None;
        if let Some(session) = &self.find.session {
            if cx
                .global::<AppSettings>()
                .settings
                .editor_use_selection_for_search()
            {
                seed = session.hits.seed();
            }
        } else if self.cursor_rows().is_none() {
            self.find.pending = Some(key);
        } else {
            return;
        }
        let bar = self.find.bar.get_or_insert_with(|| {
            let bar = cx.new(FindBar::inline);
            cx.subscribe_in(&bar, window, Self::find_event).detach();
            bar
        });
        bar.update(cx, |bar, cx| bar.show_detached(seed, window, cx));
        cx.notify();
    }

    fn step_find(&mut self, forward: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(bar) = self.find.bar.clone() else {
            return;
        };
        if bar.read(cx).is_open() {
            bar.update(
                cx,
                |bar, cx| if forward { bar.next(cx) } else { bar.prev(cx) },
            );
            return;
        }
        if self
            .cursor_key()
            .is_none_or(|key| !self.expanded.contains(&key))
        {
            return;
        }
        if !self
            .find
            .session
            .as_ref()
            .is_some_and(|s| s.source.current(self))
        {
            let bar = bar.read(cx);
            let Ok(query) = Query::new(&bar.query(cx), bar.options()) else {
                return;
            };
            let Some(mut session) = self.find_session(cx) else {
                return;
            };
            session.hits.search(Ok(query));
            self.find.session = Some(session);
        }
        self.advance_find(forward, window, cx);
    }

    fn advance_find(&mut self, forward: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(session) = self
            .find
            .session
            .as_mut()
            .filter(|s| !s.hits.ranges.is_empty())
        else {
            return;
        };
        let selection = match &session.source {
            Source::File(editor) => editor.update(cx, |e, cx| e.selection_range(cx)),
            Source::Reader(_) => {
                let Some(reader) = &self.reading else { return };
                reader.text.selection().range()
            }
        };
        session.hits.step_from(selection, forward);
        if let Some(bar) = self.find.bar.clone().filter(|bar| bar.read(cx).is_open()) {
            self.report_find(&bar, true, None, cx);
        } else if let Some(hit) = session.hits.selected() {
            session.source.focus(cx).focus(window, cx);
            self.select_match(hit, cx);
        }
    }

    fn find_event(
        &mut self,
        bar: &Entity<FindBar>,
        event: &FindBarEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            FindBarEvent::Closed => {
                if self.last_text_focus == Some(bar.read(cx).find.focus_handle(cx).downgrade()) {
                    self.last_text_focus = None;
                }
                if self.find.focused(window, cx) {
                    let focus = self
                        .find
                        .session
                        .as_ref()
                        .filter(|s| s.source.current(self))
                        .map_or_else(|| self.focus_handle.clone(), |s| s.source.focus(cx));
                    focus.focus(window, cx);
                }
                self.find.clear_highlights(cx);
                cx.notify();
            }
            FindBarEvent::Changed => cx.notify(),
            FindBarEvent::Query { text, .. } => self.query_find(bar, text, cx),
            FindBarEvent::Step { forward } => self.advance_find(*forward, window, cx),
        }
    }

    fn query_find(&mut self, bar: &Entity<FindBar>, text: &str, cx: &mut Context<Self>) {
        let Some(session) = &mut self.find.session else {
            return;
        };
        let select = !session.hits.opening;
        let error = session
            .hits
            .search(Query::new(text, bar.read(cx).options()));
        self.report_find(bar, select, error, cx);
    }

    fn report_find(
        &mut self,
        bar: &Entity<FindBar>,
        select: bool,
        error: Option<String>,
        cx: &mut Context<Self>,
    ) {
        let Some(session) = self
            .find
            .session
            .as_ref()
            .filter(|s| s.source.current(self))
        else {
            return;
        };
        let hits = &session.hits;
        bar.update(cx, |bar, cx| {
            bar.set_tally(hits.current, hits.ranges.len(), error, cx)
        });
        if let Source::File(editor) = &session.source {
            editor.update(cx, |e, cx| e.set_search(Some(hits.ranges.clone()), cx));
        }
        if let Some(hit) = hits.selected().filter(|_| select) {
            self.select_match(hit, cx);
        }
        cx.notify();
    }

    fn select_match(&mut self, hit: Range<usize>, cx: &mut Context<Self>) {
        let Some(key) = self.cursor_key() else { return };
        match self.rows.get_mut(&key) {
            Some(CardRows::Split(_)) => {
                self.move_reader(|text, _| text.select(hit.start, hit.end), cx);
            }
            Some(CardRows::File(file)) => {
                file.editor.update(cx, |e, cx| e.select_range(hit, cx));
                cx.notify();
            }
            None => {}
        }
    }

    pub(in super::super) fn check_find(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Entity<FindBar>> {
        let bar = self.find.bar.clone()?;
        let open = bar.read(cx).is_open();
        let source = self.cursor.and_then(|i| self.sources.get(i));
        if let Some(card) =
            source.filter(|s| Skin::current(cx) == Skin::Fleet && self.expanded.contains(&s.key))
        {
            if open
                && self.find.pending.as_ref() == Some(&card.key)
                && self.cursor.is_some_and(|i| self.read_error(i).is_none())
            {
                match self.cursor_rows() {
                    None => return Some(bar),
                    Some(CardRows::File(file))
                        if file.editor.read(cx).eval_view_bounds().size.height <= px(0.) =>
                    {
                        window.request_animation_frame();
                        return Some(bar);
                    }
                    _ => {}
                }
                if let Some(mut session) = self.find_session(cx) {
                    self.find.pending = None;
                    session.hits.opening = false;
                    self.find.session = Some(session);
                    let query = bar.read(cx).query(cx);
                    self.query_find(&bar, &query, cx);
                }
            }
            if self
                .find
                .session
                .as_ref()
                .is_some_and(|s| s.source.current(self))
            {
                return open.then_some(bar);
            }
        }
        if !open {
            self.find.session = None;
            return None;
        }
        if self.find.focused(window, cx)
            || self
                .find
                .session
                .as_ref()
                .is_some_and(|s| s.source.focus(cx).is_focused(window))
        {
            self.focus_handle.focus(window, cx);
        }
        self.find.clear_highlights(cx);
        self.find.session = None;
        bar.update(cx, FindBar::close);
        None
    }
}

#[cfg(test)]
mod tests {
    use super::super::{tests::rows, DiffRow};
    use super::*;
    use weep_text::search::SearchOptions;

    fn query(text: &str) -> Result<Query, String> {
        Query::new(text, SearchOptions::default())
    }

    fn case_sensitive_query(text: &str) -> Result<Query, String> {
        Query::new(
            text,
            SearchOptions {
                case_sensitive: true,
                ..Default::default()
            },
        )
    }

    #[test]
    fn search_from_the_list_prefers_the_working_copy_when_it_has_text() {
        assert_eq!(rows("before", "after").search_pane(), Some(Pane::New));
        assert_eq!(rows("before", "").search_pane(), Some(Pane::Old));
        assert_eq!(rows("", "").search_pane(), None);
    }

    #[test]
    fn a_search_steps_and_wraps_only_in_its_own_column() {
        let rows = rows("🍎 price\r\n\tprice", "price + price");
        let buffer = Buffer::new(&rows.source(Pane::Old).unwrap());
        let mut hits = Matches::new(&buffer, 0..0);
        assert_eq!(hits.search(query("")), None);
        assert_eq!(hits.search(query("price")), None);
        assert_eq!(&*hits.ranges, &[2..7, 9..14]);
        assert_eq!(hits.current, Some(0));
        for (forward, expected) in [(true, 1), (true, 0), (false, 1)] {
            hits.step_from(hits.selected().unwrap(), forward);
            assert_eq!(hits.current, Some(expected));
        }
        let mut marked = Vec::new();
        hits.line(0, |a, b, _| marked.push(a..b));
        hits.line(1, |a, b, _| marked.push(a..b));
        assert_eq!(
            marked,
            vec![5..10, weep_text::TAB_WIDTH..weep_text::TAB_WIDTH + 5]
        );
    }

    #[test]
    fn index_search_uses_local_offsets_and_the_active_options() {
        use crate::diff_view::{staged::Preview, Side};

        let mut rows = rows("price", "price");
        let pane = Pane::Index(2);
        rows.previews.push(Preview {
            edit: 2,
            before: 0,
            lines: vec![Side {
                number: 41,
                text: "Price prices price".into(),
                spans: vec![],
            }],
        });
        let buffer = Buffer::new(&rows.source(pane).unwrap());
        let mut hits = Matches::new(&buffer, 0..0);
        hits.search(query("price"));
        assert_eq!(hits.ranges.len(), 3);
        hits.search(Query::new(
            "price",
            SearchOptions {
                case_sensitive: true,
                whole_word: true,
                ..Default::default()
            },
        ));
        assert_eq!(hits.selected(), Some(13..18));
        rows.previews.clear();
        assert!(rows.source(pane).is_none());
    }

    #[test]
    fn reopening_uses_the_selected_match_even_where_two_matches_touch() {
        let mut hits = Matches::new(&Buffer::new("λλλ"), 1..2);
        hits.search(query("λ"));
        assert_eq!(hits.current, Some(1));
        hits.search(case_sensitive_query("λ"));
        assert_eq!(hits.selected(), Some(1..2));
        hits.step_from(hits.selected().unwrap(), true);
        assert_eq!(hits.current, Some(2));
        hits.step_from(hits.selected().unwrap(), false);
        assert_eq!(hits.current, Some(1));
    }

    #[test]
    fn a_stepped_match_keeps_its_range_when_its_number_changes() {
        let mut hits = Matches::new(&Buffer::new("Λλλλλ"), 0..0);
        hits.search(query("λ"));
        hits.step_from(0..1, false);
        assert_eq!(hits.current, Some(4));
        hits.search(case_sensitive_query("λ"));
        assert_eq!(hits.current, Some(3));
        assert_eq!(hits.selected(), Some(4..5));
        hits.search(case_sensitive_query("λλ"));
        assert_eq!(hits.selected(), Some(1..3));
    }

    #[test]
    fn stepping_after_a_click_starts_at_the_new_selection() {
        let mut hits = Matches::new(&Buffer::new("aa aa aa"), 0..0);
        hits.search(query("aa"));
        hits.step_from(7..7, true);
        assert_eq!(hits.selected(), Some(0..2));
        hits.step_from(6..8, false);
        assert_eq!(hits.selected(), Some(3..5));
    }

    #[test]
    fn a_refresh_keeps_the_matched_text_visible_across_new_folds() {
        let text = (0..100).map(|i| format!("line {i}\n")).collect::<String>();
        let mut prior = rows(&text, &text.replace("line 36\n", "other\n"));
        let buffer = Buffer::new(&text);
        let mut hits = Matches::new(&buffer, 0..0);
        hits.search(query(""));
        hits.search(Query::new(
            r"(?s)line 38\n.*?line 50\n",
            SearchOptions {
                regex: true,
                ..Default::default()
            },
        ));
        let selection = buffer.line_to_char(38)..buffer.line_to_char(51);
        assert_eq!(
            hits.selected_lines(selection.start..selection.end - 1),
            None
        );
        let lines = hits.selected_lines(selection).unwrap();
        assert_eq!(lines, 38..51);
        prior.reveal_rows(Pane::Old, lines.clone());
        assert_eq!(prior.viewport.reveal.take().unwrap().len(), 13);

        let mut next = rows(&text, &text.replace("line 45\n", "other\n"));
        next.keep_view(&prior, Some((Pane::Old, lines.clone())), true, false);
        assert_eq!(next.viewport.reveal.take(), Some(38..51));

        let mut inserted = rows(&text, &text.replace("line 45\n", "extra\nline 45\n"));
        inserted.keep_view(&next, Some((Pane::Old, lines)), true, false);
        assert_eq!(inserted.viewport.reveal.take(), Some(38..52));
    }

    #[test]
    fn hidden_lines_open_for_the_entire_match_and_bad_patterns_clear_it() {
        let old = (0..100).map(|i| format!("line {i}\n")).collect::<String>();
        let mut rows = rows(&old, &old.replace("line 36\n", "other\n"));
        let buffer = Buffer::new(&old);
        let mut hits = Matches::new(&buffer, 0..buffer.len_chars());
        assert_eq!(hits.seed().as_deref(), Some("line 0"));
        let regex = |s| {
            Query::new(
                s,
                SearchOptions {
                    regex: true,
                    ..Default::default()
                },
            )
        };
        hits.search(query("line 0"));
        hits.search(regex(r"(?s)line 8\n.*?line 70\n"));
        let lines = hits
            .selected_lines(buffer.line_to_char(8)..buffer.line_to_char(71))
            .unwrap();
        rows.reveal_rows(Pane::Old, lines);
        assert!(rows
            .paired
            .iter()
            .filter_map(|row| match row {
                DiffRow::Fold(f) if f.len != 0 => Some(f.open),
                _ => None,
            })
            .all(|open| open));
        assert!(hits.search(regex("[")).is_some());
        assert!(hits.ranges.is_empty());
        assert_eq!(hits.current, None);
    }
}
