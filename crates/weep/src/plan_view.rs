//! A query plan in a tab of the Query Output tool (the databases pack, step
//! 18; `weep_db::plan`): the plan as a foldable tree with a column for each
//! figure the database gave, the selected step's details beside it, and the
//! database's own text in place of the tree.
//!
//! - The line over the plan says whether the statement was run and what the
//!   database says of the whole (its planning's time), after the two ways
//!   to see it, Tree and Text. A plan with no tree (a text of a shape not
//!   known, a statement SQLite has nothing to say of) is its text.
//! - Left folds a step or goes to the one it is under, Right unfolds it or
//!   goes in; a double click or the chevron folds. Ctrl+C copies the step,
//!   or in the text all of it; so does the menu.
//! - Fleet has no such view: the rows are the Symbols tool's, the header the
//!   data grid's words, the text the output log's (`docs/fleet-probe.md`).

use crate::actions::QueryOutputCopy;
use crate::assets::icon;
use crate::git_tool::tui_list;
use crate::menu::MenuEntry;
use crate::rust_tools::{measure_width, ToolEvent, ToolShell};
use crate::scrollbar::scrollbar;
use crate::settings::AppSettings;
use crate::skin::{self, Cell, FrameBars, RowScroll, Skin};
use crate::theme::{Metrics, Theme};
use crate::tooltip::Tooltip;
use gpui::{
    div, prelude::*, px, uniform_list, AnyElement, App, ClipboardItem, Context, ElementId,
    EventEmitter, FocusHandle, Focusable, MouseButton, MouseDownEvent, Render, ScrollStrategy,
    SharedString, UniformListScrollHandle, Window,
};
use std::cell::Cell as Shared;
use std::collections::HashSet;
use std::rc::Rc;
use weep_db::plan::{Figure, Node, Plan};

/// A figure's column, at 100 % (estimate).
const FIGURE_WIDTH: f32 = 84.;
/// The details beside the tree, at 100 % (estimate). Where the tool is
/// narrower than three of them they are a step's tooltip.
const DETAILS_WIDTH: f32 = 300.;
/// The same two on the tui grid, in cells.
const TUI_FIGURE: usize = 11;
const TUI_DETAILS: usize = 40;
const TUI_INDENT: usize = 2;
/// The chars from which a line of the text gets a tooltip with all of it.
const LONG_LINE: usize = 60;

pub struct PlanView {
    shell: ToolShell,
    plan: Rc<Plan>,
    /// The database's text shown in place of the tree.
    text: bool,
    folded: HashSet<Vec<usize>>,
    /// The selected step.
    selected: Vec<usize>,
    /// The selected line of the text.
    line: Option<usize>,
    reveal: bool,
    scroll: UniformListScrollHandle,
    tui_scroll: RowScroll,
    width: Rc<Shared<f32>>,
    /// The output tool's bars on its island's frame (the tui skin).
    bars: FrameBars,
}

impl EventEmitter<ToolEvent> for PlanView {}

impl Focusable for PlanView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.shell.focus_handle()
    }
}

/// The plan's line: whether it ran, then the database's figures for the
/// whole.
fn summary(plan: &Plan) -> String {
    let facts = plan
        .facts
        .iter()
        .map(|(name, value)| format!("{name}: {value}"));
    let words = std::iter::once(plan.state_words().to_string());
    words.chain(facts).collect::<Vec<_>>().join("   ")
}

/// A step's words after what it does: its object, then its note.
fn rest(node: &Node) -> String {
    let parts = [node.object.as_deref(), node.note.as_deref()];
    parts.into_iter().flatten().collect::<Vec<_>>().join("  ")
}

fn has_details(plan: &Plan) -> bool {
    let rows = plan.rows(&HashSet::new());
    rows.iter().any(|row| !row.node.details.is_empty())
}

impl PlanView {
    pub fn new(plan: Plan, bars: FrameBars, cx: &mut Context<Self>) -> Self {
        let mut view = PlanView {
            shell: ToolShell::new(cx),
            plan: Rc::default(),
            text: false,
            folded: HashSet::new(),
            selected: vec![0],
            line: None,
            reveal: true,
            scroll: UniformListScrollHandle::new(),
            tui_scroll: RowScroll::default(),
            width: Rc::default(),
            bars,
        };
        view.set_plan(plan, cx);
        view
    }

    /// Another plan in this one's place; the way it is seen stays.
    pub fn set_plan(&mut self, plan: Plan, cx: &mut Context<Self>) {
        self.plan = Rc::new(plan);
        self.folded.clear();
        self.selected = vec![0];
        self.line = None;
        self.reveal = true;
        self.tui_scroll.reset();
        cx.notify();
    }

    /// Whether the text is what shows.
    fn as_text(&self) -> bool {
        self.text || self.plan.roots.is_empty()
    }

    fn show_text(&mut self, text: bool, cx: &mut Context<Self>) {
        self.text = text;
        self.reveal = true;
        self.tui_scroll.reset();
        cx.notify();
    }

    fn toggle(&mut self, path: &[usize], cx: &mut Context<Self>) {
        if !self.folded.remove(path) {
            self.folded.insert(path.to_vec());
        }
        cx.notify();
    }

    fn click(
        &mut self,
        path: Vec<usize>,
        count: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.shell.focus_handle().focus(window, cx);
        if count == 2 {
            self.toggle(&path, cx);
        }
        self.selected = path;
        cx.notify();
    }

    fn click_line(&mut self, line: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.shell.focus_handle().focus(window, cx);
        self.line = Some(line);
        cx.notify();
    }

    fn copied(&self) -> Option<String> {
        match self.as_text() {
            true => Some(self.plan.raw.clone()),
            false => self.plan.at(&self.selected).map(Node::text),
        }
    }

    fn copy(&mut self, _: &QueryOutputCopy, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(text) = self.copied() {
            cx.write_to_clipboard(ClipboardItem::new_string(text));
        }
    }

    fn menu(&mut self, at: impl Into<crate::menu::Origin>, cx: &mut Context<Self>) {
        let mut entries = Vec::new();
        if !self.as_text() {
            if let Some(text) = self.copied() {
                entries.push(MenuEntry::custom("Copy Step", move |_, cx| {
                    cx.write_to_clipboard(ClipboardItem::new_string(text.clone()));
                }));
            }
        }
        let raw = self.plan.raw.clone();
        entries.push(MenuEntry::custom("Copy Plan as Text", move |_, cx| {
            cx.write_to_clipboard(ClipboardItem::new_string(raw.clone()));
        }));
        if !self.as_text() {
            entries.push(MenuEntry::Separator);
            let (open, shut) = (cx.entity(), cx.entity());
            entries.push(MenuEntry::custom("Expand All", move |_, cx| {
                open.update(cx, |this, cx| {
                    this.folded.clear();
                    cx.notify();
                });
            }));
            entries.push(MenuEntry::custom("Collapse All", move |_, cx| {
                shut.update(cx, |this, cx| {
                    let rows = this.plan.rows(&HashSet::new());
                    let open = rows.iter().filter(|row| !row.node.children.is_empty());
                    let all: HashSet<Vec<usize>> = open.map(|row| row.path.clone()).collect();
                    this.folded = all;
                    this.selected.truncate(1);
                    cx.notify();
                });
            }));
        }
        cx.emit(ToolEvent::menu(at, entries));
    }

    /// The selected step's row.
    fn cursor(&self) -> Option<usize> {
        let rows = self.plan.rows(&self.folded);
        rows.iter().position(|row| row.path == self.selected)
    }

    /// The selected step's details, a name and a value each: its note
    /// whole first, which its row cuts.
    fn details(&self) -> Vec<(String, String)> {
        let Some(node) = self.plan.at(&self.selected) else {
            return Vec::new();
        };
        let title = (node.operation.clone(), rest(node));
        std::iter::once(title).chain(node.details.clone()).collect()
    }
}

impl crate::list::ListKeys for PlanView {
    fn list_page(&self, _: &Window, cx: &App) -> usize {
        let m = cx.global::<Metrics>();
        let row = if self.as_text() {
            m.terminal_text(&cx.global::<AppSettings>().settings).1
        } else {
            m.tree_row_height
        };
        crate::list::uniform_page(&self.scroll, row, cx)
    }
    fn list_len(&mut self, _: &mut Context<Self>) -> usize {
        match self.as_text() {
            true => self.plan.raw.lines().count(),
            false => self.plan.rows(&self.folded).len(),
        }
    }
    fn list_cursor(&mut self, _: &mut Context<Self>) -> Option<usize> {
        match self.as_text() {
            true => self.line,
            false => self.cursor(),
        }
    }
    fn list_set_cursor(&mut self, ix: usize, _: &mut Window, cx: &mut Context<Self>) {
        if self.as_text() {
            self.line = Some(ix);
        } else if let Some(row) = self.plan.rows(&self.folded).get(ix) {
            self.selected = row.path.clone();
        }
        self.reveal = true;
        cx.notify();
    }
    fn list_left(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        if !self.as_text() {
            self.selected = self.plan.left(&self.selected, &mut self.folded);
            self.reveal = true;
            cx.notify();
        }
    }
    fn list_right(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        if !self.as_text() {
            self.selected = self.plan.right(&self.selected, &mut self.folded);
            self.reveal = true;
            cx.notify();
        }
    }
    fn list_confirm(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        if !self.as_text() {
            self.toggle(&self.selected.clone(), cx);
        }
    }
    fn list_context_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let at = self.shell.anchor.menu(window.mouse_position());
        self.menu(at, cx);
    }
}

impl Render for PlanView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let root = crate::list::keys(self.shell.list_root("QueryOutput", cx), cx)
            .on_action(cx.listener(Self::copy))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|this, e: &MouseDownEvent, window, cx| {
                    this.shell.focus_handle().focus(window, cx);
                    this.menu(e.position, cx);
                }),
            );
        let body = match Skin::current(cx) == Skin::Tui {
            true => self.render_tui(window, cx),
            false => self.render_fleet(window, cx),
        };
        root.child(body)
    }
}

/// The words where the plan has neither a tree nor a text.
const NOTHING: &str = "The database gives no plan for this statement";

impl PlanView {
    fn render_fleet(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.global::<Theme>().clone();
        let m = *cx.global::<Metrics>();
        let entity = cx.entity();
        let as_text = self.as_text();
        let chip = |name: &'static str, text: bool| {
            let on = as_text == text;
            let entity = entity.clone();
            div()
                .id(name)
                .h(px(m.tree_row_height - 2. * m.tree_row_inset))
                .flex_shrink_0()
                .px(px(m.debug_section_pad_x))
                .flex()
                .items_center()
                .rounded(px(m.tree_row_radius))
                .cursor_pointer()
                .map(|d| match on {
                    true => d.bg(theme.list_bg_selected).text_color(theme.text_primary),
                    false => d
                        .text_color(theme.text_secondary)
                        .hover(|s| s.bg(theme.list_bg_hovered)),
                })
                .on_click(move |_, _, cx| entity.update(cx, |this, cx| this.show_text(text, cx)))
                .child(name)
        };
        let words = SharedString::from(summary(&self.plan));
        let head = div()
            .h(px(m.tree_row_height))
            .flex_shrink_0()
            .px(px(m.panel_pad_x))
            .flex()
            .items_center()
            .gap(px(m.tree_icon_gap))
            .whitespace_nowrap()
            .when(!self.plan.roots.is_empty(), |d| {
                d.child(chip("Tree", false)).child(chip("Text", true))
            })
            .child(
                div()
                    .id("plan-summary")
                    .min_w_0()
                    .flex_1()
                    .pl(px(m.debug_section_pad_x))
                    .truncate()
                    .text_color(theme.text_secondary)
                    .tooltip(Tooltip::text(words.clone()))
                    .child(words),
            );
        let body = match as_text {
            true => self.text_fleet(window, cx),
            false => self.tree_fleet(window, cx),
        };
        div()
            .size_full()
            .relative()
            .flex()
            .flex_col()
            .child(measure_width(&self.width))
            .child(head)
            .child(body)
            .into_any_element()
    }

    fn tree_fleet(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.global::<Theme>().clone();
        let m = *cx.global::<Metrics>();
        let focused = self.shell.focus_handle().is_focused(window);
        let details_width = DETAILS_WIDTH * m.zoom;
        let beside = has_details(&self.plan) && self.width.get() >= 3. * details_width;
        let figures = Rc::new(self.plan.figures());
        let time = self.plan.time_words();
        let column = px(FIGURE_WIDTH * m.zoom);
        let cursor = self.cursor();
        if std::mem::take(&mut self.reveal) {
            if let Some(ix) = cursor {
                self.scroll.scroll_to_item(ix, ScrollStrategy::Nearest);
            }
        }
        let header = div()
            .h(px(m.tree_row_height))
            .flex_shrink_0()
            .px(px(m.panel_pad_x))
            .flex()
            .items_center()
            .whitespace_nowrap()
            .text_color(theme.text_secondary)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .pl(px(m.tree_pad_left))
                    .child("Step"),
            )
            .children(figures.iter().map(|figure| {
                div()
                    .id(figure.title())
                    .w(column)
                    .flex_shrink_0()
                    .pr(px(m.panel_pad_x))
                    .flex()
                    .justify_end()
                    .when(*figure == Figure::Time, |d| d.tooltip(Tooltip::text(time)))
                    .child(figure.title())
            }));
        let count = self.plan.rows(&self.folded).len();
        let (plan, folded) = (self.plan.clone(), Rc::new(self.folded.clone()));
        let entity = cx.entity();
        let anchor = self.shell.anchor.clone();
        let row_theme = theme.clone();
        let list =
            uniform_list("plan-rows", count, move |range, _, _| {
                let theme = &row_theme;
                let rows = plan.rows(&folded);
                range
                    .filter_map(|ix| {
                        let row = rows.get(ix)?;
                        let node = row.node;
                        let chosen = cursor == Some(ix);
                        let (click, fold, menu) = (entity.clone(), entity.clone(), entity.clone());
                        let paths = [row.path.clone(), row.path.clone(), row.path.clone()];
                        let [click_path, fold_path, menu_path] = paths;
                        let chevron = div()
                            .id(ElementId::NamedInteger("plan-chevron".into(), ix as u64))
                            .size(px(m.icon_size))
                            .flex_shrink_0()
                            .mr(px(m.tree_icon_gap))
                            .when(!node.children.is_empty(), |d| {
                                let path = match row.folded {
                                    true => "expui/general/chevronRight",
                                    false => "expui/general/chevronDown",
                                };
                                d.child(icon(path, m.icon_size, theme.icon_secondary))
                                    .on_click(move |_, _, cx| {
                                        cx.stop_propagation();
                                        fold.update(cx, |this, cx| this.toggle(&fold_path, cx));
                                    })
                            });
                        let text = match chosen && focused {
                            true => theme.list_text_focused,
                            false => theme.list_text,
                        };
                        let dim = match chosen && focused {
                            true => theme.list_text_focused,
                            false => theme.text_secondary,
                        };
                        let note = node.note.clone().unwrap_or_default();
                        Some(
                            div()
                                .id(ElementId::NamedInteger("plan-row".into(), ix as u64))
                                .h(px(m.tree_row_height))
                                .w_full()
                                .px(px(m.panel_pad_x))
                                .py(px(m.tree_row_inset))
                                .on_click(move |e, window, cx| {
                                    let count = e.click_count();
                                    let path = click_path.clone();
                                    click
                                        .update(cx, |this, cx| this.click(path, count, window, cx));
                                })
                                .on_mouse_down(MouseButton::Right, move |_, _, cx| {
                                    // The menu itself is the view's.
                                    menu.update(cx, |this, cx| {
                                        this.selected = menu_path.clone();
                                        cx.notify();
                                    });
                                })
                                .child(
                                    div()
                                        .size_full()
                                        .relative()
                                        .flex()
                                        .items_center()
                                        .pl(px(m.tree_pad_left
                                            + row.depth as f32 * m.symbols_tree_indent))
                                        .rounded(px(m.tree_row_radius))
                                        .whitespace_nowrap()
                                        .overflow_hidden()
                                        .text_color(text)
                                        .map(|d| match (chosen, focused) {
                                            (true, true) => d.bg(theme.list_bg_focused),
                                            (true, false) => d.bg(theme.list_bg_selected),
                                            _ => d.hover(|s| s.bg(theme.list_bg_hovered)),
                                        })
                                        .when(chosen, |d| d.child(anchor.child()))
                                        .child(chevron)
                                        .child(
                                            div()
                                                .id(ElementId::NamedInteger(
                                                    "plan-step".into(),
                                                    ix as u64,
                                                ))
                                                .when(!beside, |d| {
                                                    d.tooltip(Tooltip::text(node.text()))
                                                })
                                                .flex_1()
                                                .min_w_0()
                                                .flex()
                                                .gap(px(m.popup_pad))
                                                .overflow_hidden()
                                                .child(div().flex_shrink_0().child(
                                                    SharedString::from(node.operation.clone()),
                                                ))
                                                .children(node.object.clone().map(|object| {
                                                    div()
                                                        .flex_shrink_0()
                                                        .font_weight(gpui::FontWeight::SEMIBOLD)
                                                        .child(SharedString::from(object))
                                                }))
                                                .child(
                                                    div()
                                                        .min_w_0()
                                                        .truncate()
                                                        .text_color(dim)
                                                        .child(SharedString::from(note)),
                                                ),
                                        )
                                        .children(figures.iter().map(|figure| {
                                            div()
                                                .w(column)
                                                .flex_shrink_0()
                                                .pr(px(m.panel_pad_x))
                                                .flex()
                                                .justify_end()
                                                .child(SharedString::from(figure.shown(node)))
                                        })),
                                )
                                .into_any_element(),
                        )
                    })
                    .collect()
            })
            .track_scroll(&self.scroll)
            .size_full();
        let base = self.scroll.0.borrow().base_handle.clone();
        let details = beside.then(|| {
            let mut lines = self.details();
            let (title, words) = match lines.is_empty() {
                true => Default::default(),
                false => lines.remove(0),
            };
            div()
                .id("plan-details")
                .w(px(details_width))
                .h_full()
                .flex_shrink_0()
                .px(px(m.panel_pad_x))
                .border_l_1()
                .border_color(theme.separator)
                .overflow_y_scroll()
                .flex()
                .flex_col()
                .child(
                    div()
                        .flex_shrink_0()
                        .text_color(theme.text_primary)
                        .child(title),
                )
                .when(!words.is_empty(), |d| {
                    d.child(div().flex_shrink_0().child(SharedString::from(words)))
                })
                .children(lines.into_iter().map(|(name, value)| {
                    div()
                        .flex_shrink_0()
                        .flex()
                        .flex_wrap()
                        .gap_x(px(m.tree_icon_gap))
                        .child(
                            div()
                                .text_color(theme.text_secondary)
                                .child(SharedString::from(format!("{name}:"))),
                        )
                        .child(div().min_w_0().child(SharedString::from(value)))
                }))
        });
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .flex()
                    .flex_col()
                    .child(header)
                    .child(
                        div()
                            .flex_1()
                            .min_h_0()
                            .relative()
                            .child(list)
                            .child(scrollbar(
                                "plan-scrollbar",
                                &base,
                                m.scrollbar_thumb,
                                &theme,
                                &m,
                            )),
                    ),
            )
            .children(details)
            .into_any_element()
    }

    fn text_fleet(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.global::<Theme>().clone();
        let m = *cx.global::<Metrics>();
        if self.plan.raw.is_empty() {
            return div()
                .px(px(m.run_tool_pad_x))
                .text_color(theme.text_secondary)
                .child(NOTHING)
                .into_any_element();
        }
        let focused = self.shell.focus_handle().is_focused(window);
        let (font_size, line_height) = m.terminal_text(&cx.global::<AppSettings>().settings);
        let lines: Rc<Vec<String>> = Rc::new(self.plan.raw.lines().map(str::to_string).collect());
        if std::mem::take(&mut self.reveal) {
            let at = self.line.unwrap_or(0);
            self.scroll.scroll_to_item(at, ScrollStrategy::Nearest);
        }
        let selected = self.line;
        let entity = cx.entity();
        let row_theme = theme.clone();
        let anchor = self.shell.anchor.clone();
        let list = uniform_list("plan-lines", lines.len(), move |range, _, _| {
            range
                .map(|ix| {
                    let click = entity.clone();
                    let chosen = selected == Some(ix);
                    let line = lines[ix].clone();
                    div()
                        .id(ElementId::NamedInteger("plan-line".into(), ix as u64))
                        .h(px(line_height))
                        .w_full()
                        .px(px(m.run_tool_pad_x))
                        .relative()
                        .truncate()
                        .when(chosen && focused, |d| d.bg(row_theme.list_bg_focused))
                        .when(chosen && !focused, |d| d.bg(row_theme.list_bg_selected))
                        .when(chosen, |d| d.child(anchor.child()))
                        .when(line.chars().count() > LONG_LINE, |d| {
                            d.tooltip(Tooltip::text(line.clone()))
                        })
                        .on_click(move |_, window, cx| {
                            click.update(cx, |this, cx| this.click_line(ix, window, cx));
                        })
                        .child(SharedString::from(line))
                        .into_any_element()
                })
                .collect()
        })
        .track_scroll(&self.scroll)
        .size_full();
        let base = self.scroll.0.borrow().base_handle.clone();
        div()
            .flex_1()
            .min_h_0()
            .relative()
            .font_family(theme.mono_font.clone())
            .text_size(px(font_size))
            .line_height(px(line_height))
            .text_color(theme.text_primary)
            .child(list)
            .child(scrollbar(
                "plan-scrollbar",
                &base,
                m.scrollbar_thumb,
                &theme,
                &m,
            ))
            .into_any_element()
    }

    /// The tui skin: a row with `[Tree]` `[Text]` and the summary, a row of
    /// the columns' names, then the steps with `▾` and `▸`, the details
    /// right of a rule or in a step's tooltip.
    fn render_tui(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.global::<Theme>().clone();
        let m = *cx.global::<Metrics>();
        let cell = Cell::current(cx);
        let (cols, grid_rows) = self.shell.tui_grid();
        let focused = self.shell.focus_handle().is_focused(window);
        let entity = cx.entity();
        let as_text = self.as_text();
        let row = || {
            div()
                .h(px(cell.h))
                .flex_shrink_0()
                .flex()
                .whitespace_nowrap()
                .overflow_hidden()
        };
        let gap = |n: usize| div().w(cell.cols(n)).flex_shrink_0();
        let ways = match self.plan.roots.is_empty() {
            true => 0,
            false => 14,
        };
        let way = |name: &'static str, text: bool| {
            let entity = entity.clone();
            crate::list_popup::tui_toggle(name, name, as_text == text, &theme, cell)
                .on_click(move |_, _, cx| entity.update(cx, |this, cx| this.show_text(text, cx)))
        };
        let words = skin::fit_text(&summary(&self.plan), cols.saturating_sub(ways + 2));
        let head = row()
            .w(cell.cols(cols))
            .child(gap(1))
            .when(ways > 0, |d| {
                d.child(way("Tree", false))
                    .child(gap(1))
                    .child(way("Text", true))
                    .child(gap(1))
            })
            .child(
                div()
                    .text_color(theme.text_secondary)
                    .child(SharedString::from(words)),
            );
        let line = |text: String, chosen: bool| {
            row()
                .when(chosen && focused, |d| d.bg(theme.list_bg_focused))
                .when(chosen && !focused, |d| d.bg(theme.list_bg_selected))
                .text_color(match chosen && focused {
                    true => theme.list_text_focused,
                    false => theme.list_text,
                })
                .child(SharedString::from(text))
        };
        let beside = !as_text && has_details(&self.plan) && cols >= 3 * TUI_DETAILS;
        let list_cols = match beside {
            true => cols - TUI_DETAILS - 1,
            false => cols,
        };
        let above = 1 + usize::from(!as_text);
        let visible = grid_rows.saturating_sub(above);
        let mut children: Vec<AnyElement> = Vec::new();
        let mut columns = None;
        let total;
        if as_text {
            let lines: Vec<&str> = match self.plan.raw.is_empty() {
                true => vec![NOTHING],
                false => self.plan.raw.lines().collect(),
            };
            total = lines.len();
            if std::mem::take(&mut self.reveal) {
                crate::file_tree::reveal_rows(&mut self.tui_scroll, self.line, total, visible);
            }
            let top = self.tui_scroll.top.min(total.saturating_sub(visible));
            self.tui_scroll.top = top;
            for (ix, text) in lines.iter().enumerate().skip(top).take(visible) {
                let click = entity.clone();
                let text = format!(" {}", skin::fit_text(text, cols.saturating_sub(2)));
                children.push(
                    line(text, self.line == Some(ix))
                        .w(cell.cols(cols))
                        .id(ElementId::NamedInteger(
                            "plan-line".into(),
                            (ix - top) as u64,
                        ))
                        .on_click(move |_, window, cx| {
                            click.update(cx, |this, cx| this.click_line(ix, window, cx));
                        })
                        .into_any_element(),
                );
            }
        } else {
            let figures = self.plan.figures();
            let step_cols = list_cols.saturating_sub(figures.len() * TUI_FIGURE + 1);
            let right = |text: &str| format!("{text:>width$}", width = TUI_FIGURE);
            let names: String = figures.iter().map(|f| right(f.title())).collect();
            columns = Some(
                row()
                    .w(cell.cols(list_cols))
                    .text_color(theme.text_secondary)
                    .child(gap(1))
                    .child(div().w(cell.cols(step_cols)).flex_shrink_0().child("Step"))
                    .child(SharedString::from(names)),
            );
            let plan = self.plan.clone();
            let rows = plan.rows(&self.folded);
            total = rows.len();
            let cursor = self.cursor();
            if std::mem::take(&mut self.reveal) {
                crate::file_tree::reveal_rows(&mut self.tui_scroll, cursor, total, visible);
            }
            let top = self.tui_scroll.top.min(total.saturating_sub(visible));
            self.tui_scroll.top = top;
            for (ix, shown) in rows.iter().enumerate().skip(top).take(visible) {
                let node = shown.node;
                let chevron = match (node.children.is_empty(), shown.folded) {
                    (true, _) => "  ",
                    (_, true) => "▸ ",
                    (_, false) => "▾ ",
                };
                let indent = " ".repeat(shown.depth * TUI_INDENT);
                let step = format!("{indent}{chevron}{}  {}", node.operation, rest(node));
                let step = skin::fit_text(step.trim_end(), step_cols.saturating_sub(1));
                let values: String = figures.iter().map(|f| right(&f.shown(node))).collect();
                let (click, menu) = (entity.clone(), entity.clone());
                let (click_path, menu_path) = (shown.path.clone(), shown.path.clone());
                let chevron_at = 1 + shown.depth * TUI_INDENT;
                let fold = (!node.children.is_empty()).then(|| {
                    let (fold, path) = (entity.clone(), shown.path.clone());
                    div()
                        .id(ElementId::NamedInteger("plan-chevron".into(), ix as u64))
                        .absolute()
                        .top_0()
                        .left(cell.cols(chevron_at))
                        .w(cell.cols(2))
                        .h(px(cell.h))
                        .on_click(move |_, _, cx| {
                            cx.stop_propagation();
                            fold.update(cx, |this, cx| this.toggle(&path, cx));
                        })
                });
                let chosen = cursor == Some(ix);
                children.push(
                    line(String::new(), chosen)
                        .w(cell.cols(list_cols))
                        .relative()
                        .id(ElementId::NamedInteger(
                            "plan-row".into(),
                            (ix - top) as u64,
                        ))
                        .when(chosen, |d| d.child(self.shell.anchor.child()))
                        .on_click(move |e, window, cx| {
                            let count = e.click_count();
                            let path = click_path.clone();
                            click.update(cx, |this, cx| this.click(path, count, window, cx));
                        })
                        .on_mouse_down(MouseButton::Right, move |_, _, cx| {
                            menu.update(cx, |this, cx| {
                                this.selected = menu_path.clone();
                                cx.notify();
                            });
                        })
                        .child(gap(1))
                        .child(
                            div()
                                .id(ElementId::NamedInteger(
                                    "plan-step".into(),
                                    (ix - top) as u64,
                                ))
                                .when(!beside, |d| d.tooltip(Tooltip::text(node.text())))
                                .w(cell.cols(step_cols))
                                .flex_shrink_0()
                                .child(SharedString::from(step)),
                        )
                        .child(SharedString::from(values))
                        .children(fold)
                        .into_any_element(),
                );
            }
        }
        let list = tui_list(
            "plan-list",
            &entity,
            |this: &mut PlanView| &mut this.tui_scroll,
            self.tui_scroll.top,
            total,
            list_cols,
            visible,
            div()
                .flex()
                .flex_col()
                .children(children)
                .into_any_element(),
            cell,
            &self.bars,
        );
        let side = beside.then(|| {
            let room = TUI_DETAILS - 2;
            let mut lines: Vec<(String, bool)> = Vec::new();
            for (ix, (name, value)) in self.details().into_iter().enumerate() {
                let text = match ix {
                    0 => format!("{name}  {value}"),
                    _ => format!("{name}: {value}"),
                };
                let wrapped = skin::wrap(text.trim_end(), room);
                lines.extend(wrapped.into_iter().map(|line| (line, ix == 0)));
            }
            div()
                .flex()
                .flex_shrink_0()
                .child(skin::vrule(
                    cell,
                    grid_rows.saturating_sub(1),
                    theme.separator,
                    m,
                ))
                .child(gap(1))
                .child(div().w(cell.cols(room)).flex().flex_col().children(
                    lines.into_iter().take(visible + 1).map(|(text, title)| {
                        row()
                            .text_color(match title {
                                true => theme.text_primary,
                                false => theme.text_secondary,
                            })
                            .child(SharedString::from(text))
                    }),
                ))
        });
        div()
            .flex()
            .flex_col()
            .child(head)
            .child(
                div()
                    .flex()
                    .child(div().flex().flex_col().children(columns).child(list))
                    .children(side),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_line_over_a_plan_says_whether_it_ran() {
        let mut plan = Plan {
            facts: vec![("Planning Time".into(), "0.9 ms".into())],
            ..Plan::default()
        };
        assert_eq!(summary(&plan), "Planned, not run   Planning Time: 0.9 ms");
        plan.ran = true;
        plan.undone = true;
        assert!(summary(&plan).starts_with("Run, its changes rolled back"));
    }

    #[test]
    fn a_step_s_words_leave_out_what_it_lacks() {
        let mut node = Node {
            operation: "Sort".into(),
            ..Node::default()
        };
        assert_eq!(rest(&node), "");
        node.note = Some("total DESC".into());
        assert_eq!(rest(&node), "total DESC");
        node.object = Some("orders".into());
        assert_eq!(rest(&node), "orders  total DESC");
    }
}
