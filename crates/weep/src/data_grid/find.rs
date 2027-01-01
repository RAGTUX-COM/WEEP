use super::{Cell, DataGrid, Editing, Geo, Grid, Selection, Shown};
use crate::find::{grid_bar_height, FindBar, FindBarEvent};
use crate::theme::Metrics;
use gpui::{div, prelude::*, px, Context, Div, Entity, Window};
use std::ops::Range;
use weep_text::search::Query;

pub(super) struct PageFind {
    pub(super) bar: Entity<FindBar>,
    origin: Cell,
    query: Option<Query>,
    hits: Vec<Hit>,
    reveal: bool,
}

#[derive(Debug)]
pub(super) struct Hit {
    cell: Cell,
    pub(super) bytes: Range<usize>,
}

fn matches(grid: &Grid, edit: Option<&Editing>, query: &Query) -> Vec<Hit> {
    let mut hits = Vec::new();
    for row in 0..grid.row_count() {
        for col in 0..grid.column_count() {
            let cell = Cell { row, col };
            let (value, _) = Shown::at(grid, edit, cell);
            let text = value.searchable();
            let found = if query.options.whole_word {
                query.regex().captures(&text).and_then(|caps| caps.get(1))
            } else {
                query.regex().find(&text)
            };
            if let Some(m) = found {
                hits.push(Hit {
                    cell,
                    bytes: m.range(),
                });
            }
        }
    }
    hits
}

fn locate(hits: &[Hit], head: Cell) -> Result<usize, usize> {
    hits.binary_search_by_key(&(head.row, head.col), |hit| (hit.cell.row, hit.cell.col))
}

fn destination(hits: &[Hit], from: Cell, step: Option<bool>) -> Option<Cell> {
    if hits.is_empty() {
        return None;
    }
    let at = locate(hits, from);
    let i = match (at, step) {
        (Ok(i), Some(true)) => i + 1,
        (Ok(i) | Err(i), Some(false)) => i.checked_sub(1).unwrap_or(hits.len() - 1),
        (Ok(i) | Err(i), _) => i,
    };
    Some(hits[i % hits.len()].cell)
}

impl PageFind {
    pub(super) fn hit(&self, cell: Cell) -> Option<&Hit> {
        locate(&self.hits, cell).ok().map(|idx| &self.hits[idx])
    }
}

impl DataGrid {
    pub(super) fn show_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.commit_edit(window, cx) {
            return;
        }
        let find = self.find.get_or_insert_with(|| {
            let bar = cx.new(FindBar::grid);
            cx.subscribe_in(&bar, window, Self::find_event).detach();
            PageFind {
                bar,
                origin: Cell::default(),
                query: None,
                hits: Vec::new(),
                reveal: false,
            }
        });
        find.origin = self.selection.head;
        find.bar
            .update(cx, |bar, cx| bar.show_detached(None, window, cx));
    }

    pub(super) fn close_find(&self, cx: &mut Context<Self>) -> bool {
        let Some(find) = self.find.as_ref().filter(|f| f.bar.read(cx).is_open()) else {
            return false;
        };
        find.bar.update(cx, |bar, cx| bar.close(cx));
        true
    }

    pub(super) fn step_find(&mut self, forward: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(find) = self.find.as_ref().filter(|f| f.bar.read(cx).is_open()) else {
            self.show_find(window, cx);
            return;
        };
        let bar = find.bar.clone();
        if self.commit_edit(window, cx) {
            bar.update(
                cx,
                |bar, cx| if forward { bar.next(cx) } else { bar.prev(cx) },
            );
        }
    }

    fn find_event(
        &mut self,
        bar: &Entity<FindBar>,
        event: &FindBarEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(find) = &mut self.find else { return };
        match event {
            FindBarEvent::Closed => {
                find.query = None;
                find.hits = Vec::new();
                find.reveal = true;
                self.focus_handle.focus(window, cx);
            }
            FindBarEvent::Changed => {}
            FindBarEvent::Step { forward } => {
                self.select_found(self.selection.head, Some(*forward));
            }
            FindBarEvent::Query { text, .. } => match Query::new(text, bar.read(cx).options()) {
                Ok(query) => {
                    find.hits = matches(&self.grid, self.edit.as_ref(), &query);
                    find.query = Some(query);
                    let origin = find.origin;
                    self.select_found(origin, None);
                }
                Err(error) => {
                    find.query = None;
                    find.hits.clear();
                    bar.update(cx, |bar, cx| {
                        bar.set_tally(None, 0, (!error.is_empty()).then_some(error), cx)
                    });
                }
            },
        }
        cx.notify();
    }

    pub(super) fn refresh_find(&mut self, select: bool, cx: &mut Context<Self>) {
        let Some(find) = &mut self.find else { return };
        if !find.bar.read(cx).is_open() {
            return;
        }
        find.origin = self.selection.head;
        let Some(query) = &find.query else { return };
        find.hits = matches(&self.grid, self.edit.as_ref(), query);
        if select {
            self.select_found(self.selection.head, None);
        }
    }

    fn select_found(&mut self, from: Cell, step: Option<bool>) {
        let Some(find) = &mut self.find else { return };
        if let Some(cell) = destination(&find.hits, from, step) {
            self.selection = Selection::at(cell);
            find.reveal = true;
            self.reveal_head();
        }
    }

    pub(super) fn find_row(
        &mut self,
        geo: Geo,
        m: &Metrics,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let find = self.find.as_mut()?;
        if std::mem::take(&mut find.reveal) {
            cx.on_next_frame(window, |this, _, cx| {
                this.reveal_head();
                cx.notify();
            });
        }
        if !find.bar.read(cx).is_open() {
            return None;
        }
        if find.query.is_some() {
            let current = locate(&find.hits, self.selection.head).ok();
            find.bar.update(cx, |bar, cx| {
                bar.set_tally(current, find.hits.len(), None, cx)
            });
        }
        let height = if geo.tui {
            geo.row_h * find.bar.read(cx).tui_rows() as f32
        } else {
            grid_bar_height(m)
        };
        Some(
            div()
                .relative()
                .when(self.text_toggle && !geo.tui, |d| {
                    d.mr(px(m.md_layout_right
                        + m.md_layout_cell
                        + 2. * m.md_layout_pad))
                })
                .h(px(height))
                .min_h_0()
                .child(find.bar.clone()),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use weep_db::{
        edit::{Changes, NewValue},
        Column, ResultSet, Value,
    };
    use weep_text::search::SearchOptions;

    fn sample() -> Grid {
        Grid::new(
            ResultSet {
                columns: vec![Column::default(); 2],
                rows: vec![
                    vec![Value::Text("Blue Blue".into()), Value::Null],
                    vec![
                        Value::Text("blueberry".into()),
                        Value::Text("Лето\nblue".into()),
                    ],
                    vec![
                        Value::Text(String::new()),
                        Value::Text("тег — BLUE!".into()),
                    ],
                ],
                more: true,
            },
            0,
            None,
        )
    }

    fn cells(hits: &[Hit]) -> Vec<(usize, usize)> {
        hits.iter().map(|h| (h.cell.row, h.cell.col)).collect()
    }

    #[test]
    fn one_stop_per_cell_in_display_order() {
        let grid = sample();
        let hits = matches(
            &grid,
            None,
            &Query::new("blue", SearchOptions::default()).unwrap(),
        );
        assert_eq!(cells(&hits), [(0, 0), (1, 0), (1, 1), (2, 1)]);
        let first = Cell::default();
        let last = Cell { row: 2, col: 1 };
        let empty = Cell { row: 0, col: 1 };
        assert_eq!(destination(&hits, first, None), Some(first));
        assert_eq!(destination(&hits, first, Some(false)), Some(last));
        assert_eq!(destination(&hits, last, Some(true)), Some(first));
        assert_eq!(destination(&hits, empty, None), Some(hits[1].cell));
        assert_eq!(destination(&hits, empty, Some(true)), Some(hits[1].cell));
        assert_eq!(destination(&hits, empty, Some(false)), Some(first));
        assert_eq!(destination(&[], empty, Some(true)), None);
    }

    #[test]
    fn words_use_the_inner_match_in_unicode_text() {
        let grid = sample();
        let mut options = SearchOptions {
            whole_word: true,
            ..Default::default()
        };
        let hits = matches(&grid, None, &Query::new("blue", options.clone()).unwrap());
        assert_eq!(cells(&hits), [(0, 0), (1, 1), (2, 1)]);
        assert_eq!(&"тег — BLUE!"[hits[2].bytes.clone()], "BLUE");
        options.case_sensitive = true;
        assert_eq!(
            cells(&matches(&grid, None, &Query::new("blue", options).unwrap())),
            [(1, 1)]
        );
    }

    #[test]
    fn empty_text_and_sql_null_are_distinct() {
        let grid = sample();
        let regex = SearchOptions {
            regex: true,
            ..Default::default()
        };
        let empty = Query::new("^$", regex.clone()).unwrap();
        let null = Query::new("^NULL$", regex).unwrap();
        assert_eq!(cells(&matches(&grid, None, &empty)), [(2, 0)]);
        assert_eq!(cells(&matches(&grid, None, &null)), [(0, 1)]);
    }

    #[test]
    fn sort_and_unsubmitted_edits_replace_the_old_hits() {
        let mut grid = sample();
        let mut changes = Changes::default();
        changes.set(
            0,
            0,
            NewValue::Value(Value::Text("gold".into())),
            &Value::Text("Blue Blue".into()),
        );
        let edit = Editing {
            target: Err("Read-only".into()),
            changes,
            editor: None,
            note: None,
            preview: false,
            submitting: None,
        };
        let gold = Query::new("gold", Default::default()).unwrap();
        let blue = Query::new("Blue Blue", Default::default()).unwrap();
        assert_eq!(cells(&matches(&grid, None, &blue)), [(0, 0)]);
        assert!(matches(&grid, Some(&edit), &blue).is_empty());
        assert_eq!(cells(&matches(&grid, Some(&edit), &gold)), [(0, 0)]);
        grid.toggle_sort(0);
        let row = grid.source_row(0);
        assert_ne!(row, Some(0));
        let hits = matches(&grid, Some(&edit), &gold);
        assert_eq!(hits.len(), 1);
        assert_eq!(grid.source_row(hits[0].cell.row), Some(0));
        assert!(matches(&grid, None, &gold).is_empty());
    }
}
