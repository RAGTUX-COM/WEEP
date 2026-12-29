//! The Markdown preview beside a Markdown file's editor, and Fleet's
//! `markdown/*` edits.
//!
//! Fleet 1.48 opens a `.md` file with its preview to the right of the text
//! inside the same tab, the two halves split by a 2 px gap in the window's
//! colour. Under the status badge at the tab's top right sits a layout
//! button; with the preview hidden, the pointer on it opens a group of
//! three, "Show Preview Below", "Show Preview Only" and "Show Preview on
//! the Right" (each with its Alt+P), and with it shown, a click hides it.
//! `toggle-split-preview` (Alt+P) hides the preview and shows it again in
//! the layout it had. The status badge moves to the preview's top right;
//! the find bar stays over the text. Each editor of a Markdown file has its
//! own preview, made with the editor and dropped with it, so a split, a
//! second window and a restored session each get theirs (right, shown).
//! The edits (`markdown/toggle-bold` and the rest) apply to every
//! selection of the focused editor when it holds Markdown; anywhere else
//! they pass the chord on to the action it also stands for (Ctrl+B
//! `go-to-declaration` and so on).

use super::*;
use crate::empty_state::{EmptyButton, EmptyState};
use crate::markdown_preview::{MarkdownPreview, PreviewEvent};
use crate::menu::MenuEntry;
use gpui::{AnyElement, InteractiveElement};
use std::collections::HashMap;
use std::ops::Range;
use weep_markdown::table::Op;
use weep_markdown::Align;
use weep_syntax::Language;

/// Where the preview goes in the tab.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum PreviewLayout {
    #[default]
    Right,
    Below,
    Only,
}

impl PreviewLayout {
    fn fit(self, size: gpui::Size<Pixels>, m: &Metrics) -> Self {
        if self == Self::Right
            && size.width < px(2. * m.editor_min_width + m.md_split_line)
            && size.height >= px(2. * m.md_split_min + m.md_split_line)
        {
            Self::Below
        } else {
            self
        }
    }

    /// The group's buttons from the left for the layout `self`: `ALL` with
    /// its own swapped to the right end, where the button stands alone
    /// when the group is shut (Fleet: Below, Right, Only for Only and
    /// Right, Only, Below for Below).
    fn group(self) -> [PreviewLayout; 3] {
        let mut group = Self::ALL;
        if let Some(at) = group.iter().position(|l| *l == self) {
            group.swap(at, 2);
        }
        group
    }

    const ALL: [PreviewLayout; 3] = [
        PreviewLayout::Below,
        PreviewLayout::Only,
        PreviewLayout::Right,
    ];

    /// The tooltip's words, as Fleet's.
    fn title(self) -> &'static str {
        match self {
            PreviewLayout::Right => "Show Preview on the Right",
            PreviewLayout::Below => "Show Preview Below",
            PreviewLayout::Only => "Show Preview Only",
        }
    }

    fn icon(self) -> &'static str {
        match self {
            PreviewLayout::Right => "expui/general/splitVertically",
            PreviewLayout::Below => "expui/general/splitHorizontally",
            PreviewLayout::Only => "weep/preview-only",
        }
    }
}

/// The "ide" corner's layout toggles (`layout_toggles`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Toggle {
    Text,
    TextAndPreview,
    Preview,
}

impl Toggle {
    const ALL: [Toggle; 3] = [Toggle::Text, Toggle::TextAndPreview, Toggle::Preview];

    /// WEEP's words.
    fn title(self) -> &'static str {
        match self {
            Toggle::Text => "Show Text Only",
            Toggle::TextAndPreview => "Show Text and Preview",
            Toggle::Preview => "Show Preview Only",
        }
    }

    fn icon(self) -> &'static str {
        match self {
            Toggle::Text => "weep/text-only",
            Toggle::TextAndPreview => "expui/general/splitVertically",
            Toggle::Preview => "weep/preview-only",
        }
    }
}

pub(super) fn layout_width(m: &Metrics, multiple: bool) -> f32 {
    let controls = 4. * m.md_layout_cell + 2. * (m.corner_toggle_gap + m.corner_gap);
    let arrows = if multiple {
        2. * m.editor_tab_scroll_box + m.editor_tab_gap
    } else {
        0.
    };
    // Reserve five em for the filename between the icon and the close button.
    let tab = 2. * (m.editor_tab_border + m.icon_size)
        + m.editor_tab_pad_left
        + m.editor_tab_pad_right
        + m.editor_tab_icon_gap
        + m.editor_tab_close_gap
        + 5. * m.ui_font_size;
    controls + arrows + tab + 2. * m.panel_pad_x
}

/// The toggle that is on for a preview `shown` (or not) in `layout`.
fn toggle_of(shown: bool, layout: PreviewLayout) -> Toggle {
    match (shown, layout) {
        (false, _) => Toggle::Text,
        (true, PreviewLayout::Only) => Toggle::Preview,
        (true, _) => Toggle::TextAndPreview,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Placement {
    Tab,
    Tool,
    Hidden,
    Collapsed,
}

impl Placement {
    fn in_tab(self, shown: bool, layout: PreviewLayout) -> Option<PreviewLayout> {
        (self == Self::Tab && shown).then_some(layout)
    }
}

#[derive(Clone)]
struct Preview {
    view: Entity<MarkdownPreview>,
    shown: bool,
    layout: PreviewLayout,
    /// The last split of the two (Right or Below), for the "ide" corner's
    /// "Editor and Preview" toggle after "Preview" (`weep.editor.corner`).
    split: PreviewLayout,
    /// The text half's share of the room beside (Right) and above (Below)
    /// the preview, each kept while the other layout shows (in memory, as
    /// the rest of the preview's state).
    ratio_right: f32,
    ratio_below: f32,
    /// Where the split line was painted last, for its handle, and the
    /// body holding both halves.
    line: Rc<Cell<Bounds<Pixels>>>,
    body: Rc<Cell<Bounds<Pixels>>>,
}

impl Preview {
    fn ratio(&self, layout: PreviewLayout) -> f32 {
        match layout {
            PreviewLayout::Below => self.ratio_below,
            _ => self.ratio_right,
        }
    }
}

/// The line between a Markdown file's text and its preview being dragged:
/// the editor whose tab it is in.
#[derive(Clone, Copy)]
struct MdSplitDrag {
    editor: EntityId,
    layout: PreviewLayout,
}

/// The text half's share of the room (the body's `extent` less the
/// `line`) when the line is dragged to `pointer` (from the body's start),
/// the line's centre following the pointer and each half keeping `min`;
/// a body too small for two minimums is halved.
fn split_ratio(extent: f32, line: f32, pointer: f32, min: f32) -> f32 {
    let room = extent - line;
    if room <= 2. * min || room <= 0. {
        return 0.5;
    }
    (pointer - line / 2.).clamp(min, room - min) / room
}

/// The split line's handle: `hit` across the painted `line`, as long as it.
fn split_handle(line: Bounds<Pixels>, hit: Pixels, below: bool) -> Bounds<Pixels> {
    if below {
        let y = line.top() + (line.size.height - hit) / 2.;
        Bounds::new(point(line.left(), y), gpui::size(line.size.width, hit))
    } else {
        let x = line.left() + (line.size.width - hit) / 2.;
        Bounds::new(point(x, line.top()), gpui::size(hit, line.size.height))
    }
}

/// Per editor (by entity): its preview, whether it shows and where; and the
/// editor whose layout button has the pointer.
#[derive(Default)]
pub(super) struct Previews {
    views: HashMap<EntityId, Preview>,
    source: Option<EntityId>,
    tool: Option<Placement>,
    hovered: Option<EntityId>,
    /// The editor whose layout button was clicked while the pointer has
    /// not left it since: its group stays shut, as Fleet's does.
    clicked: Option<EntityId>,
    /// Each editor's group of layout buttons, 0 shut to 1 open.
    groups: HashMap<EntityId, (crate::drawer::Drawer, f32)>,
}

impl Previews {
    fn return_to_tab(&mut self, id: EntityId) {
        if self.source == Some(id) && self.tool.is_some() {
            self.tool = Some(Placement::Tab);
        }
    }

    fn follow(&mut self, source: Option<EntityId>, selected: bool) {
        if self.tool == Some(Placement::Collapsed) && self.source == source && !selected {
            return;
        }
        if !selected || source.is_none() {
            self.tool = None;
        } else if self.source != source || matches!(self.tool, None | Some(Placement::Collapsed)) {
            self.tool = Some(Placement::Tool);
        }
        self.source = source;
    }

    fn toggle_tool(&mut self, id: EntityId, standalone: bool) -> bool {
        self.tool = Some(match self.placement(id) {
            Placement::Tool if standalone => Placement::Collapsed,
            Placement::Tool => Placement::Hidden,
            Placement::Hidden | Placement::Collapsed => Placement::Tool,
            Placement::Tab => return false,
        });
        true
    }

    fn placement(&self, id: EntityId) -> Placement {
        self.tool
            .filter(|_| self.source == Some(id))
            .unwrap_or(Placement::Tab)
    }

    fn in_tab(&self, id: EntityId) -> Option<PreviewLayout> {
        let p = self.views.get(&id)?;
        self.placement(id).in_tab(p.shown, p.layout)
    }
}

fn is_markdown(editor: &Entity<EditorView>, cx: &App) -> bool {
    editor.read(cx).language(cx) == Some(Language::Markdown)
}

fn can_preview(editor: &Entity<EditorView>, cx: &App) -> bool {
    is_markdown(editor, cx) && editor.read(cx).document.read(cx).too_big().is_none()
}

impl Workspace {
    pub(super) fn focus_preview_source(&self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(id) = self.docked_active {
            if self.panel_showing(ToolTab::docked(id)).is_none() {
                return;
            }
        }
        if let Some(editor) = self.active_editor().filter(|e| can_preview(e, cx)) {
            editor.focus_handle(cx).focus(window, cx);
        }
    }

    fn preview_source(&self) -> Option<&Entity<EditorView>> {
        let id = self.markdown.source?;
        self.every_tab().find(|t| t.id() == id)?.editor()
    }

    fn active_preview_tab(&self) -> Option<&Tab> {
        self.panes
            .get(self.active_pane)?
            .active_tab()
            .filter(|tab| matches!(&tab.view, TabView::Tool(t) if t.tab.tool == Tool::Preview))
    }

    fn standalone_preview(&self) -> Option<Side> {
        Side::ALL.into_iter().find(|&side| {
            let panel = self.panel(side);
            panel.halves.len() == 1 && panel.tools == [ToolTab::single(Tool::Preview)]
        })
    }

    fn preview_tool_focused(&self, window: &Window, cx: &App) -> bool {
        self.panel_showing(ToolTab::single(Tool::Preview))
            .is_some_and(|half| half.focus_handle.contains_focused(window, cx))
            || self
                .active_preview_tab()
                .is_some_and(|tab| tab.focus_handle(cx).contains_focused(window, cx))
    }

    pub(super) fn follow_preview_tool(&mut self, window: &Window, cx: &mut Context<Self>) {
        let hosted = self.docked_active.is_none() && self.active_preview_tab().is_some();
        let from_panel = !self.docked.is_empty()
            && self.preview_tool_focused(window, cx)
            && self
                .markdown
                .source
                .is_some_and(|id| self.docked_place(id).is_some());
        let editor = if hosted || from_panel {
            self.preview_source()
        } else {
            self.active_editor()
        };
        let source = editor.filter(|e| can_preview(e, cx));
        let id = source.map(|e| e.entity_id());
        let selected = id.is_some() && self.in_front(|tab| tab.tool == Tool::Preview);
        if let Some(editor) = source
            .filter(|e| selected && !self.markdown.views.contains_key(&e.entity_id()))
            .cloned()
        {
            self.add_preview(&editor, cx);
        }
        self.markdown.follow(id, selected);
    }

    pub(super) fn preview_tool(
        &self,
        theme: &Theme,
        m: &Metrics,
        cx: &Context<Self>,
    ) -> AnyElement {
        let preview = self
            .markdown
            .source
            .and_then(|id| self.markdown.views.get(&id));
        if let (Some(Placement::Tool), Some(preview)) = (self.markdown.tool, preview) {
            return preview.view.clone().into_any_element();
        }
        let description = match self.markdown.tool {
            Some(Placement::Tab) if preview.is_some_and(|p| p.shown) => {
                "The preview is open in the editor"
            }
            Some(_) => "The preview is hidden",
            None if self.markdown.source.is_some() => return div().size_full().into_any_element(),
            None if self.active_editor().is_some_and(|e| is_markdown(e, cx)) => {
                "This Markdown file is too large to preview"
            }
            None => "Open a Markdown file to preview it here",
        };
        let button = self.markdown.tool.map(|_| {
            let owner = cx.weak_entity();
            EmptyButton {
                id: "markdown-preview-here",
                label: "Show Preview Here",
                chord: None,
                on_click: Rc::new(move |_, cx| {
                    let _ = owner.update(cx, |this, cx| {
                        this.markdown.tool = Some(Placement::Tool);
                        cx.notify();
                    });
                }),
            }
        });
        let empty = EmptyState {
            icon: Tool::Preview.icon(),
            glyph: "¶",
            title: Tool::Preview.label(),
            description,
            button,
        };
        if crate::skin::Skin::current(cx) == crate::skin::Skin::Tui {
            gpui::container_query(move |bounds, _, cx| {
                let cell = crate::skin::Cell::current(cx);
                let cols = crate::skin::Cell::fit(bounds.width, cell.w);
                let rows = crate::skin::Cell::fit(bounds.height, cell.h);
                empty.tui(cell, cols, rows, cx.global::<Theme>())
            })
            .into_any_element()
        } else {
            empty.fleet(theme, m)
        }
    }

    /// A new editor on a Markdown file opens with its preview, as Fleet's does.
    pub(super) fn markdown_editor_created(
        &mut self,
        editor: &Entity<EditorView>,
        cx: &mut Context<Self>,
    ) {
        if can_preview(editor, cx) {
            self.add_preview(editor, cx);
        }
    }

    fn add_preview(&mut self, editor: &Entity<EditorView>, cx: &mut Context<Self>) {
        let id = editor.entity_id();
        if self.markdown.views.contains_key(&id) {
            return;
        }
        let root = Some(self.root.clone());
        let view = cx.new(|cx| MarkdownPreview::new(editor, root, cx));
        cx.subscribe(&view, |this, _, event: &PreviewEvent, cx| match event {
            PreviewEvent::OpenFile(path, anchor) => {
                if let (Some(editor), Some(anchor)) = (this.edit_path(path, cx), anchor) {
                    this.go_to_anchor(&editor, anchor, cx);
                }
            }
        })
        .detach();
        cx.observe_release(editor, move |this, _, _| {
            this.markdown.views.remove(&id);
        })
        .detach();
        self.markdown.views.insert(
            id,
            Preview {
                view,
                shown: true,
                layout: PreviewLayout::default(),
                split: PreviewLayout::default(),
                ratio_right: 0.5,
                ratio_below: 0.5,
                line: Rc::new(Cell::new(Bounds::default())),
                body: Rc::new(Cell::new(Bounds::default())),
            },
        );
    }

    /// Whether `editor`'s text is out of sight: its preview shows alone
    /// ("Show Preview Only").
    pub(super) fn text_hidden(&self, editor: &Entity<EditorView>, cx: &App) -> bool {
        self.markdown.in_tab(editor.entity_id()) == Some(PreviewLayout::Only)
            && can_preview(editor, cx)
    }

    /// Whether the active editor's text is out of sight: the find bar and its
    /// replace and occurrence keys do nothing then, as Fleet's Ctrl+F does
    /// nothing in "Show Preview Only".
    pub(super) fn active_text_hidden(&self, cx: &App) -> bool {
        self.active_editor().is_some_and(|editor| {
            // A CSV file's table hides its text the same way.
            self.text_hidden(editor, cx) || self.table_hides_text(editor, cx)
        })
    }

    /// Keys never reach text nobody can see: a hidden editor that gets the
    /// focus (a tab switched to, a popup closed, a click on its tab) hands it
    /// to its preview, which takes no keys, as Fleet's does (typing in its
    /// "Show Preview Only" changed nothing).
    pub(super) fn keep_focus_off_hidden_text(&self, window: &mut Window, cx: &mut Context<Self>) {
        for (id, p) in &self.markdown.views {
            if self.markdown.placement(*id).in_tab(p.shown, p.layout) != Some(PreviewLayout::Only) {
                continue;
            }
            let editor = self
                .every_tab()
                .filter_map(|t| t.editor())
                .find(|e| e.entity_id() == *id)
                .cloned();
            let Some(editor) = editor else { continue };
            if !can_preview(&editor, cx) {
                continue;
            }
            if editor.read(cx).focus_handle(cx).is_focused(window) {
                let preview = p.view.read(cx).focus_handle(cx);
                window.defer(cx, move |window, cx| preview.focus(window, cx));
            }
        }
    }

    /// Keep the preview at the same heading as the editor.
    fn go_to_anchor(&mut self, editor: &Entity<EditorView>, anchor: &str, cx: &mut Context<Self>) {
        if !is_markdown(editor, cx) {
            return;
        }
        let text = editor.read(cx).document.read(cx).buffer.text();
        let line = weep_markdown::parse(&text).anchor_line(anchor).unwrap_or(0);
        editor.update(cx, |e, cx| e.goto(line, 0, cx));
        if let Some(preview) = self.markdown.views.get(&editor.entity_id()) {
            preview.view.update(cx, |p, cx| p.show_anchor(line, cx));
        }
    }

    /// `toggle-split-preview`: the active Markdown editor's preview, hidden
    /// or shown again in its layout.
    fn toggle_split_preview(
        &mut self,
        _: &ToggleSplitPreview,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let editor = if self.preview_tool_focused(window, cx) {
            self.preview_source()
        } else {
            self.active_editor().filter(|e| {
                e.focus_handle(cx).contains_focused(window, cx)
                    || self
                        .markdown
                        .views
                        .get(&e.entity_id())
                        .is_some_and(|p| p.view.focus_handle(cx).contains_focused(window, cx))
            })
        };
        let Some(editor) = editor.filter(|e| can_preview(e, cx)).cloned() else {
            cx.propagate();
            return;
        };
        let id = editor.entity_id();
        let panel = self.standalone_preview();
        if self.markdown.toggle_tool(id, panel.is_some()) {
            if let Some(side) = panel {
                self.panel_mut(side).open = self.markdown.placement(id) == Placement::Tool;
                self.save_layout();
                editor.focus_handle(cx).focus(window, cx);
                cx.notify();
                return;
            }
            if let Some((p, ix)) = self.tab_place(id) {
                if self.panes[p].active != Some(ix) {
                    self.activate_tab(p, ix, window, cx);
                }
            } else if self.docked_active.is_none() {
                self.reveal_docked(id, cx);
            }
            if !self.in_front(|tab| tab.tool == Tool::Preview) {
                self.set_preview(&editor, false, None, window, cx);
                return;
            }
            editor.focus_handle(cx).focus(window, cx);
            cx.notify();
            return;
        }
        self.add_preview(&editor, cx);
        let shown = match self.markdown.views.get(&editor.entity_id()) {
            Some(p) => !p.shown,
            None => return,
        };
        self.set_preview(&editor, shown, None, window, cx);
    }

    /// Shows or hides `editor`'s preview, in `layout` when given; focus goes
    /// to the preview alone in the Only layout and back to the text after.
    fn set_preview(
        &mut self,
        editor: &Entity<EditorView>,
        shown: bool,
        layout: Option<PreviewLayout>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(p) = self.markdown.views.get_mut(&editor.entity_id()) else {
            return;
        };
        p.shown = shown;
        if let Some(layout) = layout {
            p.layout = layout;
            if layout != PreviewLayout::Only {
                p.split = layout;
            }
        }
        if shown && p.layout == PreviewLayout::Only {
            p.view.read(cx).focus_handle(cx).focus(window, cx);
        } else {
            editor.read(cx).focus_handle(cx).focus(window, cx);
        }
        if self.markdown.placement(editor.entity_id()) == Placement::Tool {
            if let Some(side) = self.standalone_preview() {
                self.panel_mut(side).open = false;
                self.save_layout();
            }
        }
        self.markdown.return_to_tab(editor.entity_id());
        cx.notify();
    }

    /// `editor`'s split line dragged to `at`, its body laid out in `body`:
    /// the text half's share follows the pointer.
    fn md_split_moved(
        &mut self,
        drag: MdSplitDrag,
        at: Point<Pixels>,
        body: Bounds<Pixels>,
        cx: &mut Context<Self>,
    ) {
        let m = *cx.global::<Metrics>();
        let Some(p) = self.markdown.views.get_mut(&drag.editor) else {
            return;
        };
        let (extent, pointer) = match drag.layout {
            PreviewLayout::Below => (body.size.height, at.y - body.top()),
            _ => (body.size.width, at.x - body.left()),
        };
        let ratio = split_ratio(
            f32::from(extent),
            m.md_split_line,
            f32::from(pointer),
            m.md_split_min,
        );
        match drag.layout {
            PreviewLayout::Below => p.ratio_below = ratio,
            _ => p.ratio_right = ratio,
        }
        cx.notify();
    }

    /// The editor and its find bar, with the preview where its layout puts
    /// it when one is showing. `under` is the tui find bar's rows.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn editor_with_preview(
        &self,
        editor: &Entity<EditorView>,
        find: AnyElement,
        under: Pixels,
        theme: &Theme,
        m: &Metrics,
        window: &Window,
        cx: &Context<Self>,
    ) -> AnyElement {
        let text = |editor: &Entity<EditorView>| {
            div()
                .relative()
                .size_full()
                .child(div().size_full().pb(under).child(editor.clone()))
                .child(find)
        };
        let preview = self
            .markdown
            .views
            .get(&editor.entity_id())
            .filter(|_| can_preview(editor, cx));
        let Some(preview) = preview else {
            editor.read(cx).set_status_beside(None);
            return text(editor).into_any_element();
        };
        let tui = (crate::skin::Skin::current(cx) == crate::skin::Skin::Tui)
            .then(|| crate::skin::Cell::current(cx));
        let shown = self.markdown.in_tab(editor.entity_id()).is_some();
        let layout = preview.layout;
        let ide = crate::editor::corner::is_ide(cx);
        // The "ide" corner's counters stay over the text half, as the IDEs'
        // do; Fleet's badge goes over the preview.
        let beside = shown && layout == PreviewLayout::Right && tui.is_none() && !ide;
        // The badge goes past the text half by the line and the preview:
        // the editor adds its own width, so the preview's excess over it
        // (last frame's, as the editor's width is) goes in the gap.
        let gap = {
            let (line, body) = (preview.line.get(), preview.body.get());
            let excess = (body.right() - line.right()) - (line.left() - body.left());
            match body.size.width > px(0.) && line.size.width > px(0.) {
                true => px(m.md_split_line) + excess,
                false => px(m.md_split_line),
            }
        };
        editor.read(cx).set_status_beside(beside.then_some(gap));
        // The "ide" corner has its toggles at the end of the tab row instead
        // (`layout_toggles`).
        let buttons = (tui.is_none() && !ide)
            .then(|| self.layout_buttons(editor, shown, layout, theme, m, window, cx));
        let text = text(editor);
        let frame = div().relative().size_full();
        if !shown {
            return frame.child(text).children(buttons).into_any_element();
        }
        let id = editor.entity_id();
        let moved = cx.listener(move |this, e: &DragMoveEvent<MdSplitDrag>, _, cx| {
            let drag = *e.drag(cx);
            if drag.editor == id {
                this.md_split_moved(drag, e.event.position, e.bounds, cx);
            }
        });
        let preview = preview.clone();
        let metrics = *m;
        let body = gpui::container_query(move |size, _, cx| {
            let m = &metrics;
            let theme = cx.global::<Theme>();
            let layout = if tui.is_none() && ide {
                layout.fit(size, m)
            } else {
                layout
            };
            let line = preview.line.clone();
            // Below, the line is stretched across the column (a percentage
            // width there came out 0).
            let separator = |below: bool| match tui {
                // A column (row) of the grid with a line down (across) its centre.
                Some(cell) => {
                    let color = theme.border;
                    let m = *m;
                    canvas(
                        |_, _, _| (),
                        move |bounds: Bounds<Pixels>, _, window, _| {
                            let t = crate::skin::stroke(window, &m);
                            let quad = if below {
                                let y = crate::skin::snap(
                                    window,
                                    f32::from(bounds.origin.y) + cell.h / 2.,
                                ) - t / 2.;
                                Bounds::new(
                                    point(bounds.origin.x, px(y)),
                                    gpui::size(bounds.size.width, px(t)),
                                )
                            } else {
                                let x = crate::skin::snap(
                                    window,
                                    f32::from(bounds.origin.x) + cell.w / 2.,
                                ) - t / 2.;
                                Bounds::new(
                                    point(px(x), bounds.origin.y),
                                    gpui::size(px(t), bounds.size.height),
                                )
                            };
                            window.paint_quad(gpui::fill(quad, color));
                        },
                    )
                    .map(|c| match below {
                        true => c.h(px(cell.h)),
                        false => c.w(px(cell.w)).h_full(),
                    })
                    .flex_shrink_0()
                    .into_any_element()
                }
                // The line in the window's colour, stopping `md_split_inset`
                // short of the island's edge so island colour parts it from
                // the gap under the island: at the bottom beside the preview
                // (its top meets the tab row), at both ends below it. Where
                // it is painted goes to its handle.
                None => {
                    let inset = px(m.md_split_inset);
                    div()
                        .map(|d| match below {
                            true => d.h(px(m.md_split_line)),
                            false => d.w(px(m.md_split_line)).h_full(),
                        })
                        .flex_shrink_0()
                        .relative()
                        .child(
                            div()
                                .absolute()
                                .map(|d| match below {
                                    true => d.top_0().bottom_0().left(inset).right(inset),
                                    false => d.left_0().right_0().top_0().bottom(inset),
                                })
                                .bg(theme.background_primary)
                                .child(drag::bounds_canvas(&line)),
                        )
                        .into_any_element()
                }
            };
            // Fleet's resize highlight and the drag, `md_split_hit` across the
            // line and as long as it: laid out after the halves from where
            // the line is painted this frame, so it lies over the text half's
            // edge too and takes the pointer from it there.
            let handle = |below: bool| {
                let cell = line.clone();
                let hit = px(m.md_split_hit);
                let key = id.as_u64();
                let mut handle = div()
                    .id(ElementId::NamedInteger("md-split".into(), key))
                    .size_full()
                    .relative()
                    .occlude()
                    .map(|d| match below {
                        true => d.cursor_row_resize(),
                        false => d.cursor_col_resize(),
                    })
                    .child(crate::resize_line::resize_line(
                        ElementId::NamedInteger("md-split-line".into(), key),
                        !below,
                        theme,
                        m,
                    ))
                    .on_drag(MdSplitDrag { editor: id, layout }, |_, _, _, cx| {
                        cx.new(|_| EmptyView)
                    })
                    .into_any_element();
                canvas(
                    move |_, window, cx| {
                        let bounds = split_handle(cell.get(), hit, below);
                        handle.prepaint_as_root(
                            bounds.origin,
                            bounds.size.map(gpui::AvailableSpace::Definite),
                            window,
                            cx,
                        );
                        handle
                    },
                    |_, mut handle, window, cx| handle.paint(window, cx),
                )
                .absolute()
                .inset_0()
            };
            // The halves share the room by the ratio, each keeping
            // `md_split_min`; the tui skin's stay halves of the grid.
            let ratio = preview.ratio(layout);
            let half = |d: gpui::Div, share: f32| match tui {
                Some(_) => d.flex_1().min_w_0().min_h_0(),
                None => {
                    let min = px(m.md_split_min);
                    let mut d = d.flex_basis(px(0.)).map(|d| match layout {
                        PreviewLayout::Below => d.min_w_0().min_h(min),
                        _ => d.min_h_0().min_w(min),
                    });
                    d.style().flex_grow = Some(share);
                    d
                }
            };
            // The text's half does not clip: its status badge sits over the
            // preview to its right.
            match layout {
                // Laid right to left so the text half paints last: its badge
                // sits over the preview, not under a code block there.
                PreviewLayout::Right => div()
                    .size_full()
                    .relative()
                    .flex()
                    .flex_row_reverse()
                    .child(
                        half(div(), 1. - ratio)
                            .h_full()
                            .overflow_hidden()
                            .child(preview.view.clone()),
                    )
                    .child(separator(false))
                    .child(half(div(), ratio).h_full().child(text))
                    .child(drag::bounds_canvas(&preview.body))
                    .when(tui.is_none(), |d| {
                        d.child(handle(false)).on_drag_move(moved)
                    })
                    .into_any_element(),
                PreviewLayout::Below => div()
                    .size_full()
                    .relative()
                    .flex()
                    .flex_col()
                    // Stretched across, not `w_full`: a percentage of the
                    // column's width left the text half 0 wide.
                    .child(half(div(), ratio).child(text))
                    .child(separator(true))
                    .child(
                        half(div(), 1. - ratio)
                            .overflow_hidden()
                            .child(preview.view.clone()),
                    )
                    .when(tui.is_none(), |d| d.child(handle(true)).on_drag_move(moved))
                    .into_any_element(),
                PreviewLayout::Only => div()
                    .size_full()
                    .child(preview.view.clone())
                    .into_any_element(),
            }
        });
        frame.child(body).children(buttons).into_any_element()
    }

    /// Each editor's group of layout buttons follows the pointer, once a
    /// frame: open while the pointer is on its box and no button of it was
    /// clicked since the pointer came. While one slides the window is drawn
    /// again; no slide with `animationEnabled` off.
    pub(super) fn follow_layout_groups(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let animate = cx.global::<AppSettings>().settings.animation_enabled();
        let ms = crate::theme::metrics::MD_LAYOUT_SLIDE_MS;
        let now = std::time::Instant::now();
        let previews = &mut self.markdown;
        previews
            .groups
            .retain(|id, _| previews.views.contains_key(id));
        let mut sliding = false;
        for id in previews.views.keys() {
            let open = previews.hovered == Some(*id) && previews.clicked != Some(*id);
            let (drawer, share) = previews
                .groups
                .entry(*id)
                .or_insert((crate::drawer::Drawer::settled_in(false, ms), 0.));
            *share = drawer.follow(open, animate, now);
            sliding |= drawer.sliding();
        }
        if sliding {
            window.request_animation_frame();
        }
    }

    /// The layout button under the status badge: the layout's icon alone,
    /// lit while its preview shows; with the pointer on it a bordered box
    /// that slides open leftwards into the group of all three, the other
    /// two fading in; a click shuts the group until the pointer has left.
    #[allow(clippy::too_many_arguments)]
    fn layout_buttons(
        &self,
        editor: &Entity<EditorView>,
        shown: bool,
        layout: PreviewLayout,
        theme: &Theme,
        m: &Metrics,
        window: &Window,
        cx: &Context<Self>,
    ) -> AnyElement {
        let id = editor.entity_id();
        let hovered = self.markdown.hovered == Some(id);
        let chord = crate::keymap::hint_for(cx, "toggle-split-preview");
        // Under the badge, which sits under the find bar's band over the text
        // when the text is the tab's right edge.
        let top = match shown && layout == PreviewLayout::Right {
            true => px(0.),
            false => editor.read(cx).status_top(),
        };
        // How far the group is open, 0 to 1.
        let open = self
            .markdown
            .groups
            .get(&id)
            .map_or(0., |(_, share)| *share);
        let cells: Vec<PreviewLayout> = if open > 0. {
            layout.group().to_vec()
        } else {
            vec![layout]
        };
        let border = theme.border;
        let (idle, lit) = (theme.text_tertiary, theme.text_primary);
        // One device pixel.
        let hairline = 1. / window.scale_factor();
        let workspace = cx.entity();
        let cell = |l: PreviewLayout| {
            let editor = editor.clone();
            let workspace = workspace.clone();
            let title = l.title();
            let chord = chord.clone();
            let group = SharedString::from(format!("md-layout-{}", l.title()));
            div()
                .id(ElementId::Name(group.clone()))
                .group(group.clone())
                .w(px(m.md_layout_cell))
                .h_full()
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .flex_shrink_0()
                // The other two fade in as the group opens.
                .when(l != layout, |d| d.opacity(open))
                .child(
                    gpui::svg()
                        .path(SharedString::from(format!("icons/{}.svg", l.icon())))
                        .size(px(m.icon_size))
                        // Lit while its preview shows, and under the pointer.
                        .text_color(if shown && l == layout { lit } else { idle })
                        .group_hover(group, move |s| s.text_color(lit)),
                )
                .map(|d| match chord {
                    Some(chord) => d.tooltip(crate::tooltip::Tooltip::with_shortcut(title, chord)),
                    None => d.tooltip(crate::tooltip::Tooltip::text(title)),
                })
                .on_click(move |_, window, cx| {
                    workspace.update(cx, |this, cx| {
                        this.markdown.clicked = Some(editor.entity_id());
                        // The shown layout's button hides; any other shows.
                        let show = this.markdown.in_tab(editor.entity_id()) != Some(l);
                        // Another layout's button: the group shuts to the
                        // right end, away from the pointer, which tells of
                        // leaving only when it next moves.
                        if layout != l {
                            this.markdown.hovered = None;
                            this.markdown.clicked = None;
                        }
                        this.set_preview(&editor, show, Some(l), window, cx);
                    });
                })
        };
        let width = (1. + 2. * open) * m.md_layout_cell + 2. * m.md_layout_pad;
        let group_width = 3. * m.md_layout_cell + 2. * m.md_layout_pad;
        let hover_target = cx.entity();
        // The group's width, the box at its right end round what shows. The
        // box itself takes the hover: it occludes, so the zone behind it is
        // never the hovered one while the pointer is on the box, and opened
        // it is the whole group, so the pointer reaches the left buttons.
        div()
            .absolute()
            .top(top + px(m.md_layout_top))
            .right(px(m.md_layout_right))
            .w(px(group_width))
            .h(px(m.md_layout_button))
            .flex()
            .justify_end()
            .child(
                div()
                    .id(ElementId::NamedInteger("md-layout".into(), id.as_u64()))
                    .on_hover(move |over, _, cx| {
                        hover_target.update(cx, |this, cx| {
                            // Leaving one editor's button must not clear
                            // another's.
                            let now = match (*over, this.markdown.hovered) {
                                (true, _) => Some(id),
                                (false, Some(other)) if other != id => Some(other),
                                (false, _) => None,
                            };
                            if !*over && this.markdown.clicked == Some(id) {
                                this.markdown.clicked = None;
                            }
                            if this.markdown.hovered != now {
                                this.markdown.hovered = now;
                                cx.notify();
                            }
                        });
                    })
                    .w(px(width))
                    .h_full()
                    // A click on the buttons stays theirs: the text under
                    // them (the preview hidden) keeps its caret.
                    .occlude()
                    .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .px(px(m.md_layout_pad))
                    // The current layout's button at the right end, the
                    // others cut off at the left while the box is narrower.
                    .flex()
                    .justify_end()
                    .overflow_hidden()
                    .rounded(px(m.md_layout_radius))
                    // The island's colour cuts the current line's wash, as
                    // the badge's margin does.
                    .bg(theme.island_background)
                    .when(hovered || open > 0., |d| {
                        d.border(px(hairline)).border_color(border)
                    })
                    .children(cells.into_iter().map(cell)),
            )
            .into_any_element()
    }

    fn set_markdown_layout(
        &mut self,
        editor: &Entity<EditorView>,
        toggle: Toggle,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(p) = self.markdown.views.get(&editor.entity_id()) else {
            return;
        };
        let layout = match toggle {
            Toggle::Text => None,
            Toggle::TextAndPreview => Some(p.split),
            Toggle::Preview => Some(PreviewLayout::Only),
        };
        self.set_preview(editor, layout.is_some(), layout, window, cx);
    }

    pub(super) fn layout_entries(
        &self,
        editor: &Entity<EditorView>,
        cx: &Context<Self>,
    ) -> Vec<MenuEntry> {
        let Some(p) = self.markdown.views.get(&editor.entity_id()) else {
            return Vec::new();
        };
        let active = toggle_of(self.markdown.in_tab(editor.entity_id()).is_some(), p.layout);
        let mut entries = Vec::new();
        for toggle in Toggle::ALL {
            let workspace = cx.weak_entity();
            let editor = editor.clone();
            let mut entry = MenuEntry::custom(toggle.title(), move |window, cx| {
                let _ = workspace.update(cx, |this, cx| {
                    this.set_markdown_layout(&editor, toggle, window, cx);
                });
            });
            if let MenuEntry::Item(row) = &mut entry {
                row.extra.icon_room = true;
                if toggle == active {
                    row.extra.dot = Some(cx.global::<Theme>().border_focused);
                }
            }
            entries.push(entry);
        }
        entries.push(MenuEntry::Separator);
        entries
    }

    /// `weep.editor.corner` "ide": a Markdown editor's three layouts as
    /// toggles at the end of its tab row, as the JetBrains IDEs have them
    /// (`rust-rover-probe/reports/live-corner.md`): the text alone, the text
    /// and the preview (in the split last used, Right at first), the preview
    /// alone; the current one on a wash. None for any other tab, in the tui
    /// skin, or in the "fleet" corner.
    pub(super) fn layout_toggles(
        &self,
        editor: Option<&Entity<EditorView>>,
        theme: &Theme,
        m: &Metrics,
        cx: &Context<Self>,
    ) -> Option<AnyElement> {
        let editor = editor?;
        if !can_preview(editor, cx) {
            return None;
        }
        let p = self.markdown.views.get(&editor.entity_id())?;
        let now = toggle_of(self.markdown.in_tab(editor.entity_id()).is_some(), p.layout);
        let chord = crate::keymap::hint_for(cx, "toggle-split-preview");
        let workspace = cx.entity();
        let cell = |t: Toggle| {
            let editor = editor.clone();
            let workspace = workspace.clone();
            let on = t == now;
            let hover = theme.problems_weak_tag_bg;
            let title = t.title();
            div()
                .id(ElementId::NamedInteger(
                    SharedString::from(format!("corner-layout-{title}")),
                    editor.entity_id().as_u64(),
                ))
                .size(px(m.md_layout_cell))
                .flex_shrink_0()
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(m.md_layout_radius))
                .cursor_pointer()
                .when(on, |d| d.bg(hover))
                .hover(move |s| s.bg(hover))
                // The toggle that comes back with Alt+P says so.
                .map(|d| match (&chord, t) {
                    (Some(chord), Toggle::TextAndPreview) => {
                        d.tooltip(crate::tooltip::Tooltip::with_shortcut(title, chord.clone()))
                    }
                    _ => d.tooltip(crate::tooltip::Tooltip::text(title)),
                })
                .child(crate::assets::icon(
                    t.icon(),
                    m.icon_size,
                    if on {
                        theme.text_primary
                    } else {
                        theme.text_tertiary
                    },
                ))
                .on_click(move |_, window, cx| {
                    workspace.update(cx, |this, cx| {
                        this.set_markdown_layout(&editor, t, window, cx);
                    });
                })
        };
        Some(
            div()
                .flex_shrink_0()
                .flex()
                .items_center()
                .gap(px(m.corner_toggle_gap))
                .pl(px(m.corner_gap))
                .children(Toggle::ALL.into_iter().map(cell))
                .into_any_element(),
        )
    }

    /// The `markdown/*` handlers, for the workspace's root element.
    pub(super) fn markdown_actions<E: InteractiveElement>(e: E, cx: &mut Context<Self>) -> E {
        e.on_action(cx.listener(Self::toggle_split_preview))
            .on_action(cx.listener(|this, _: &MarkdownToggleBold, window, cx| {
                this.markdown_edit(window, cx, |t, s| weep_markdown::toggle_wrap(t, s, "**"))
            }))
            .on_action(cx.listener(|this, _: &MarkdownToggleItalic, window, cx| {
                this.markdown_edit(window, cx, weep_markdown::toggle_italic)
            }))
            .on_action(
                cx.listener(|this, _: &MarkdownToggleStrikethrough, window, cx| {
                    this.markdown_edit(window, cx, |t, s| weep_markdown::toggle_wrap(t, s, "~~"))
                }),
            )
            .on_action(cx.listener(|this, _: &MarkdownCreateCode, window, cx| {
                this.markdown_edit(window, cx, weep_markdown::create_code)
            }))
            .on_action(cx.listener(|this, _: &MarkdownCreateLink, window, cx| {
                this.markdown_edit(window, cx, weep_markdown::create_link)
            }))
            .on_action(cx.listener(|this, _: &MdSetParagraph, window, cx| {
                this.markdown_edit(window, cx, |t, s| weep_markdown::set_heading(t, s, 0))
            }))
            .on_action(cx.listener(|this, _: &MdSetHeading1, window, cx| {
                this.markdown_edit(window, cx, |t, s| weep_markdown::set_heading(t, s, 1))
            }))
            .on_action(cx.listener(|this, _: &MdSetHeading2, window, cx| {
                this.markdown_edit(window, cx, |t, s| weep_markdown::set_heading(t, s, 2))
            }))
            .on_action(cx.listener(|this, _: &MdSetHeading3, window, cx| {
                this.markdown_edit(window, cx, |t, s| weep_markdown::set_heading(t, s, 3))
            }))
            .on_action(cx.listener(|this, _: &MdSetHeading4, window, cx| {
                this.markdown_edit(window, cx, |t, s| weep_markdown::set_heading(t, s, 4))
            }))
            .on_action(cx.listener(|this, _: &MdSetHeading5, window, cx| {
                this.markdown_edit(window, cx, |t, s| weep_markdown::set_heading(t, s, 5))
            }))
            .on_action(cx.listener(|this, _: &MdSetHeading6, window, cx| {
                this.markdown_edit(window, cx, |t, s| weep_markdown::set_heading(t, s, 6))
            }))
            .on_action(cx.listener(|this, _: &MdToggleBulletList, window, cx| {
                this.markdown_edit(window, cx, |t, s| {
                    weep_markdown::toggle_list(t, s, weep_markdown::ListKind::Bullet)
                })
            }))
            .on_action(cx.listener(|this, _: &MdToggleNumberedList, window, cx| {
                this.markdown_edit(window, cx, |t, s| {
                    weep_markdown::toggle_list(t, s, weep_markdown::ListKind::Numbered)
                })
            }))
            .on_action(cx.listener(|this, _: &MdToggleTaskList, window, cx| {
                this.markdown_edit(window, cx, |t, s| {
                    weep_markdown::toggle_list(t, s, weep_markdown::ListKind::Task)
                })
            }))
            .on_action(cx.listener(|this, _: &MdTableMoveColumnLeft, window, cx| {
                this.markdown_table(window, cx, |v, cx| {
                    v.md_table_op(Op::MoveColumn(-1), None, None, cx)
                })
            }))
            .on_action(cx.listener(|this, _: &MdTableMoveColumnRight, window, cx| {
                this.markdown_table(window, cx, |v, cx| {
                    v.md_table_op(Op::MoveColumn(1), None, None, cx)
                })
            }))
            .on_action(
                cx.listener(|this, _: &MdTableInsertColumnLeft, window, cx| {
                    this.markdown_table(window, cx, |v, cx| {
                        v.md_table_op(Op::InsertColumn { after: false }, None, None, cx)
                    })
                }),
            )
            .on_action(
                cx.listener(|this, _: &MdTableInsertColumnRight, window, cx| {
                    this.markdown_table(window, cx, |v, cx| {
                        v.md_table_op(Op::InsertColumn { after: true }, None, None, cx)
                    })
                }),
            )
            .on_action(cx.listener(|this, _: &MdTableSelectColumn, window, cx| {
                this.markdown_table(window, cx, |v, cx| v.md_table_select(true, None, None, cx))
            }))
            .on_action(cx.listener(|this, _: &MdTableAlignColumnLeft, window, cx| {
                this.markdown_table(window, cx, |v, cx| {
                    v.md_table_op(Op::Align(Align::Left), None, None, cx)
                })
            }))
            .on_action(
                cx.listener(|this, _: &MdTableAlignColumnCenter, window, cx| {
                    this.markdown_table(window, cx, |v, cx| {
                        v.md_table_op(Op::Align(Align::Center), None, None, cx)
                    })
                }),
            )
            .on_action(
                cx.listener(|this, _: &MdTableAlignColumnRight, window, cx| {
                    this.markdown_table(window, cx, |v, cx| {
                        v.md_table_op(Op::Align(Align::Right), None, None, cx)
                    })
                }),
            )
            .on_action(cx.listener(|this, _: &MdTableDeleteColumn, window, cx| {
                this.markdown_table(window, cx, |v, cx| {
                    v.md_table_op(Op::DeleteColumn, None, None, cx)
                })
            }))
            .on_action(cx.listener(|this, _: &MdTableMoveRowUp, window, cx| {
                this.markdown_table(window, cx, |v, cx| {
                    v.md_table_op(Op::MoveRow(-1), None, None, cx)
                })
            }))
            .on_action(cx.listener(|this, _: &MdTableMoveRowDown, window, cx| {
                this.markdown_table(window, cx, |v, cx| {
                    v.md_table_op(Op::MoveRow(1), None, None, cx)
                })
            }))
            .on_action(cx.listener(|this, _: &MdTableInsertRowAbove, window, cx| {
                this.markdown_table(window, cx, |v, cx| {
                    v.md_table_op(Op::InsertRow { below: false }, None, None, cx)
                })
            }))
            .on_action(cx.listener(|this, _: &MdTableInsertRowBelow, window, cx| {
                this.markdown_table(window, cx, |v, cx| {
                    v.md_table_op(Op::InsertRow { below: true }, None, None, cx)
                })
            }))
            .on_action(cx.listener(|this, _: &MdTableSelectRow, window, cx| {
                this.markdown_table(window, cx, |v, cx| v.md_table_select(false, None, None, cx))
            }))
            .on_action(cx.listener(|this, _: &MdTableDeleteRow, window, cx| {
                this.markdown_table(window, cx, |v, cx| {
                    v.md_table_op(Op::DeleteRow, None, None, cx)
                })
            }))
            .on_action(cx.listener(|this, _: &MdTableFormat, window, cx| {
                this.markdown_table(window, cx, |v, cx| {
                    v.md_table_op(Op::Format, None, None, cx)
                })
            }))
            .on_action(cx.listener(|this, _: &MdTableInsert, window, cx| {
                this.markdown_table(window, cx, |v, cx| v.md_table_insert(cx))
            }))
    }

    /// The editor menu's Table row while the caret is in a Markdown table's
    /// cell (RustRover's editor menu has one): the column's and row's
    /// actions, then a separator.
    pub(super) fn markdown_table_menu(
        editor: &Entity<EditorView>,
        cx: &mut Context<Self>,
    ) -> Vec<MenuEntry> {
        if !editor.update(cx, |e, cx| e.md_table_at_caret(cx)) {
            return Vec::new();
        }
        let rows = [
            "weep/markdown/insert-column-left",
            "weep/markdown/insert-column-right",
            "weep/markdown/insert-row-above",
            "weep/markdown/insert-row-below",
            "-",
            "weep/markdown/align-column-left",
            "weep/markdown/align-column-center",
            "weep/markdown/align-column-right",
            "-",
            "weep/markdown/move-column-left",
            "weep/markdown/move-column-right",
            "weep/markdown/move-row-up",
            "weep/markdown/move-row-down",
            "-",
            "weep/markdown/select-column",
            "weep/markdown/select-row",
            "-",
            "weep/markdown/delete-column",
            "weep/markdown/delete-row",
            "-",
            "weep/markdown/format-table",
        ]
        .iter()
        .filter_map(|id| match *id {
            "-" => Some(MenuEntry::Separator),
            id => MenuEntry::action(id, cx),
        })
        .collect();
        vec![MenuEntry::submenu("Table", rows), MenuEntry::Separator]
    }

    /// A table action (`weep/markdown/...`, `editor/md_table.rs`) on the
    /// focused Markdown editor; elsewhere, or with no table at its caret,
    /// the key goes on.
    fn markdown_table(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        act: impl FnOnce(&mut EditorView, &mut Context<EditorView>) -> bool,
    ) {
        let editor = self.active_editor().cloned().filter(|e| {
            let view = e.read(cx);
            view.focus_handle(cx).is_focused(window) && !view.read_only && is_markdown(e, cx)
        });
        let Some(editor) = editor else {
            cx.propagate();
            return;
        };
        if !editor.update(cx, act) {
            cx.propagate();
        }
    }

    /// One `markdown/*` edit on each of the focused Markdown editor's
    /// selections; elsewhere the chord goes on to its other action.
    fn markdown_edit(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        edit: impl Fn(&str, Range<usize>) -> weep_markdown::Edit,
    ) {
        let editor = self.active_editor().cloned().filter(|e| {
            let view = e.read(cx);
            view.focus_handle(cx).is_focused(window) && !view.read_only && is_markdown(e, cx)
        });
        let Some(editor) = editor else {
            cx.propagate();
            return;
        };
        editor.update(cx, |view, cx| {
            let selections = view.selection_ranges(cx);
            let text = view.document.read(cx).buffer.text();
            if let Some((edits, after)) = weep_markdown::for_each(&text, &selections, &edit) {
                view.replace_and_select(edits, after, cx);
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::PreviewLayout::{Below, Only, Right};
    use super::{split_handle, split_ratio, toggle_of, Placement, Previews, Toggle};
    use gpui::EntityId;

    #[test]
    fn the_tool_borrows_only_the_active_editors_preview() {
        let mut previews = Previews::default();
        let first = EntityId::from(1);
        let second = EntityId::from(2);
        previews.follow(Some(first), true);
        assert_eq!(previews.placement(first), Placement::Tool);
        assert_eq!(previews.placement(first).in_tab(true, Only), None);
        assert_eq!(previews.placement(second).in_tab(true, Below), Some(Below));
        previews.follow(Some(second), true);
        assert_eq!(previews.placement(first).in_tab(true, Only), Some(Only));
        assert_eq!(previews.placement(second), Placement::Tool);
        previews.follow(Some(second), false);
        assert_eq!(previews.placement(second).in_tab(true, Below), Some(Below));
    }

    #[test]
    fn opening_the_tool_does_not_change_a_text_only_tab() {
        let mut previews = Previews::default();
        let editor = EntityId::from(1);
        previews.follow(Some(editor), true);
        assert_eq!(previews.placement(editor), Placement::Tool);
        previews.follow(None, true);
        assert_eq!(previews.placement(editor), Placement::Tab);
        previews.follow(Some(editor), false);
        assert_eq!(previews.placement(editor).in_tab(false, Right), None);
    }

    #[test]
    fn alt_p_hides_and_restores_the_selected_tool_across_frames() {
        let mut previews = Previews::default();
        let editor = EntityId::from(1);
        previews.follow(Some(editor), true);
        assert!(!previews.toggle_tool(EntityId::from(2), false));
        assert!(previews.toggle_tool(editor, false));
        previews.follow(Some(editor), true);
        assert_eq!(previews.placement(editor), Placement::Hidden);
        assert_eq!(previews.placement(editor).in_tab(true, Only), None);
        assert!(previews.toggle_tool(editor, false));
        assert_eq!(previews.placement(editor), Placement::Tool);
        previews.follow(Some(editor), false);
        assert!(!previews.toggle_tool(editor, false));
        assert_eq!(previews.placement(editor).in_tab(true, Only), Some(Only));
    }

    #[test]
    fn a_standalone_preview_gives_the_width_back_until_reopened() {
        let mut previews = Previews::default();
        let id = EntityId::from(1);
        previews.follow(Some(id), true);
        assert!(previews.toggle_tool(id, true));
        previews.follow(Some(id), false);
        assert_eq!(previews.placement(id), Placement::Collapsed);
        assert_eq!(previews.placement(id).in_tab(true, Right), None);
        assert!(previews.toggle_tool(id, true));
        assert_eq!(previews.placement(id), Placement::Tool);
        assert!(previews.toggle_tool(id, true));
        previews.follow(Some(id), true);
        assert_eq!(previews.placement(id), Placement::Tool);
        assert!(previews.toggle_tool(id, true));
        previews.follow(Some(EntityId::from(2)), false);
        assert_eq!(previews.placement(id), Placement::Tab);
    }

    #[test]
    fn alt_p_keeps_the_layout_chosen_while_the_tool_is_open() {
        let mut previews = Previews::default();
        let editor = EntityId::from(1);
        previews.follow(Some(editor), true);
        previews.return_to_tab(editor);
        assert_eq!(previews.placement(editor).in_tab(true, Below), Some(Below));
        assert!(!previews.toggle_tool(editor, false));
        previews.return_to_tab(editor);
        previews.follow(Some(editor), true);
        assert_eq!(previews.placement(editor).in_tab(false, Below), None);
        assert!(!previews.toggle_tool(editor, false));
    }

    /// The layout's own button swapped to the right end.
    #[test]
    fn the_group_ends_with_the_layout_itself() {
        assert_eq!(Right.group(), [Below, Only, Right]);
        assert_eq!(Only.group(), [Below, Right, Only]);
        assert_eq!(Below.group(), [Right, Only, Below]);
    }

    use gpui::{point, px, size, Bounds};
    use weep_keymap::{Keymap, Platform};

    #[test]
    fn narrow_rows_keep_space_for_the_name_and_tab_navigation() {
        for zoom in [0.7, 1., 1.15, 1.55, 2.] {
            let m = super::Metrics::at(zoom);
            let one = super::layout_width(&m, false);
            let many = super::layout_width(&m, true);
            assert!(one > 200. * zoom && many < 300. * zoom);
            assert!((many - one - 2. * m.editor_tab_scroll_box - m.editor_tab_gap).abs() < 0.001);
        }
    }

    #[test]
    fn the_lit_toggle_follows_the_preview() {
        assert_eq!(toggle_of(false, Only), Toggle::Text);
        assert_eq!(toggle_of(true, Right), Toggle::TextAndPreview);
        assert_eq!(toggle_of(true, Below), Toggle::TextAndPreview);
        assert_eq!(toggle_of(true, Only), Toggle::Preview);
    }

    #[test]
    fn a_narrow_split_stacks_when_both_halves_can_still_be_resized() {
        for zoom in [0.7, 1., 1.15, 1.55, 2.] {
            let m = super::Metrics::at(zoom);
            let narrow = size(px(226. * zoom), px(330. * zoom));
            let squat = size(narrow.width, px(120. * zoom));
            let wide = size(px(720. * zoom), narrow.height);
            assert_eq!(Right.fit(narrow, &m), Below);
            assert_eq!(Right.fit(squat, &m), Right);
            assert_eq!(Right.fit(wide, &m), Right);
            assert_eq!(Only.fit(narrow, &m), Only);
            assert_eq!(Below.fit(wide, &m), Below);
        }
    }

    #[test]
    fn split_ratio_follows_the_pointer() {
        assert_eq!(split_ratio(1002., 2., 501., 73.), 0.5);
        assert!((split_ratio(1002., 2., 301., 73.) - 0.3).abs() < 1e-6);
        assert!((split_ratio(1002., 2., 801., 73.) - 0.8).abs() < 1e-6);
    }

    /// Each half keeps its minimum, whichever way the pointer goes, even
    /// out of the body.
    #[test]
    fn split_ratio_keeps_both_minimums() {
        assert!((split_ratio(1002., 2., 10., 73.) - 0.073).abs() < 1e-6);
        assert!((split_ratio(1002., 2., -500., 73.) - 0.073).abs() < 1e-6);
        assert!((split_ratio(1002., 2., 995., 73.) - 0.927).abs() < 1e-6);
        assert!((split_ratio(1002., 2., 5000., 73.) - 0.927).abs() < 1e-6);
    }

    /// A body with no room for two minimums is halved.
    #[test]
    fn split_ratio_halves_a_small_body() {
        assert_eq!(split_ratio(140., 2., 20., 73.), 0.5);
        assert_eq!(split_ratio(0., 2., 20., 73.), 0.5);
    }

    /// The handle is centred across the line and runs its length.
    #[test]
    fn split_handle_is_centred_on_the_line() {
        let line = Bounds::new(point(px(500.), px(40.)), size(px(2.), px(600.)));
        let h = split_handle(line, px(8.), false);
        assert_eq!(
            h,
            Bounds::new(point(px(497.), px(40.)), size(px(8.), px(600.)))
        );
        let line = Bounds::new(point(px(6.), px(300.)), size(px(788.), px(2.)));
        let h = split_handle(line, px(8.), true);
        assert_eq!(
            h,
            Bounds::new(point(px(6.), px(297.)), size(px(788.), px(8.)))
        );
    }

    /// The `markdown/*` chords are other actions' too; gpui tries the
    /// binding added last first, so the bundled keymap must list them after
    /// the actions they share a chord with (they pass the key on outside
    /// Markdown).
    #[test]
    fn markdown_chords_come_after_the_actions_they_share() {
        let keymap = Keymap::parse(crate::assets::DEFAULT_KEYMAP).unwrap();
        for platform in [Platform::Linux, Platform::Windows, Platform::Mac] {
            let resolved = keymap.resolved(platform);
            for (ix, r) in resolved.iter().enumerate() {
                if !r.action.starts_with("markdown/") {
                    continue;
                }
                let later = resolved[ix + 1..]
                    .iter()
                    .find(|o| o.keystroke == r.keystroke && !o.action.starts_with("markdown/"));
                assert!(
                    later.is_none(),
                    "{platform:?}: {} after {}",
                    r.action,
                    later.unwrap().action
                );
            }
            assert!(resolved.iter().any(|r| r.action == "toggle-split-preview"));
        }
        assert!(crate::keymap::action_for("markdown/toggle-bold").is_some());
        assert!(crate::keymap::is_editor_action("markdown/create-link"));
    }
}
