//! The Hierarchy tool (M9, the lsp lane; `docs/rust-tools.md`): the
//! callers or the callees of a function as a tree, each level asked of the
//! language server when it is first opened (`workspace/smart/hierarchy.rs`
//! answers [`HierarchyEvent::Load`]). M12: the same tree holds a type's
//! supertypes or subtypes (the type hierarchy, of any server that has
//! one), so the tool is "Hierarchy" and its header says which it shows.
//!
//! - The header names the function and the direction; its button switches
//!   between callers and callees (the tree starts over from the function),
//!   or for a type between its supertypes and its subtypes.
//! - A row: the chevron, the badge of the item's kind as the Symbols tool
//!   draws it ([`badge_kind`]; none for a kind with no badge), the
//!   function's name, its file and line in the
//!   secondary colour, and its signature as the tooltip. A function that
//!   is its own ancestor in the tree (recursion) gets no chevron, so the
//!   tree ends there.
//! - A click selects a row and opens its call site ([`HierarchyTree::jump`]);
//!   a double click or the chevron opens or closes it. Up and Down move,
//!   Right opens, Left closes or goes to the parent, Enter opens the site.
//!   The Fleet row menu also offers the definition and each call site.
//!
//! - A root with nothing under it says so in a line below it
//!   ([`HierarchyTree::note`]: "No subtypes of Square"), and so does one
//!   whose asking failed. A type hierarchy opens on the subtypes, and on
//!   the supertypes when the type has no subtype
//!   ([`HierarchyTool::show_types`]; 2026-12-24, seen with real servers: a
//!   leaf class opened on an empty tree).
//!
//! The tree is [`HierarchyTree`], plain data with tests. Sizes are the
//! Breakpoints and Debug tools' tree rows (`tree_row_*`, `debug_*`); the
//! header is the Breakpoints tool's. Fleet has no such tool: the layout and
//! words are estimates (`docs/fleet-probe.md`, M9).

use crate::assets::icon;
use crate::empty_state::EmptyState;
use crate::git_tool::tui_list;
use crate::label::fitted;
use crate::menu::{MenuEntry, Origin};
use crate::rust_tools::{ToolEvent, ToolShell};
use crate::skin::{self, Cell, RowScroll, Skin};
use crate::theme::{Metrics, Theme};
use crate::tooltip::Tooltip;
use gpui::{
    div, prelude::*, px, AnyElement, App, Context, ElementId, EventEmitter, FocusHandle, Focusable,
    MouseButton, Render, ScrollHandle, SharedString, Window,
};
use std::path::{Path, PathBuf};
use weep_lsp::hierarchy::{Call, Item};
use weep_lsp::lsp_types::{Range as LspRange, Uri};

/// Which calls, or which types, the tree lists.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    /// Who calls the function (`callHierarchy/incomingCalls`).
    Callers,
    /// What the function calls (`callHierarchy/outgoingCalls`).
    Callees,
    /// What the type extends or implements (`typeHierarchy/supertypes`).
    Supertypes,
    /// What extends or implements the type (`typeHierarchy/subtypes`).
    Subtypes,
}

impl Direction {
    /// The direction the header's button switches to: the other one of
    /// the same hierarchy.
    pub fn other(self) -> Direction {
        match self {
            Direction::Callers => Direction::Callees,
            Direction::Callees => Direction::Callers,
            Direction::Supertypes => Direction::Subtypes,
            Direction::Subtypes => Direction::Supertypes,
        }
    }

    /// The name of what it lists, as the header's button and title say it.
    pub fn noun(self) -> &'static str {
        match self {
            Direction::Callers => "Callers",
            Direction::Callees => "Callees",
            Direction::Supertypes => "Supertypes",
            Direction::Subtypes => "Subtypes",
        }
    }

    fn switch_label(self) -> String {
        format!("Show {}", self.other().noun())
    }
}

/// One function in the tree.
#[derive(Clone, Debug)]
pub struct Node {
    pub item: Item,
    /// The calls that tie it to its parent: in its own file for a caller,
    /// in the parent's file for a callee.
    pub sites: Vec<LspRange>,
    pub parent: Option<usize>,
    /// `None` until asked for.
    pub children: Option<Vec<usize>>,
    pub expanded: bool,
    pub loading: bool,
    /// The same function as an ancestor: not opened again.
    pub repeat: bool,
}

impl Node {
    fn chevron(&self) -> Option<bool> {
        if self.repeat || self.children.as_ref().is_some_and(Vec::is_empty) {
            None
        } else {
            Some(self.expanded)
        }
    }
}

/// A row as drawn: the node, its depth, and its chevron (`None`: none).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub node: usize,
    pub depth: usize,
    pub chevron: Option<bool>,
}

#[derive(Clone, Copy, Debug)]
pub enum LoadError {
    Unsupported,
    Failed,
}

/// The tree of calls, from one function.
#[derive(Clone, Debug)]
pub struct HierarchyTree {
    pub direction: Direction,
    pub nodes: Vec<Node>,
    selected: usize,
    failure: Option<LoadError>,
    /// The other direction was asked first and held nothing.
    pub other_empty: bool,
}

impl HierarchyTree {
    /// The tree of `item`'s callers or callees, its first level asked for.
    pub fn new(item: Item, direction: Direction) -> HierarchyTree {
        HierarchyTree {
            direction,
            selected: 0,
            nodes: vec![Node {
                item,
                sites: Vec::new(),
                parent: None,
                children: None,
                expanded: true,
                loading: true,
                repeat: false,
            }],
            failure: None,
            other_empty: false,
        }
    }

    /// The line under a root that has nothing below it, once that is
    /// known: which of the two it has none of, or that nothing answered.
    pub fn note(&self) -> Option<String> {
        let root = &self.nodes[0];
        if root.loading || !root.children.as_ref().is_some_and(|c| c.is_empty()) {
            return None;
        }
        let name = &root.item.name;
        let noun = self.direction.noun().to_lowercase();
        if let Some(error) = self.failure {
            return Some(match error {
                LoadError::Unsupported => format!("Server does not provide {noun}"),
                LoadError::Failed => format!("Could not load {noun}"),
            });
        }
        Some(if self.other_empty {
            let other = self.direction.other().noun().to_lowercase();
            format!("No {other} or {noun} of {name}")
        } else {
            format!("No {noun} of {name}")
        })
    }

    pub fn root(&self) -> &Item {
        &self.nodes[0].item
    }

    /// The rows shown, depth first.
    pub fn rows(&self) -> Vec<Row> {
        let mut out = Vec::new();
        self.walk(0, 0, &mut out);
        out
    }

    fn walk(&self, ix: usize, depth: usize, out: &mut Vec<Row>) {
        let node = &self.nodes[ix];
        out.push(Row {
            node: ix,
            depth,
            chevron: node.chevron(),
        });
        if node.expanded {
            for &c in node.children.iter().flatten() {
                self.walk(c, depth + 1, out);
            }
        }
    }

    fn cursor(&self, rows: &[Row]) -> usize {
        rows.iter()
            .position(|row| row.node == self.selected)
            .expect("the selected node is visible")
    }

    fn ancestors(&self, ix: usize) -> impl Iterator<Item = usize> + '_ {
        std::iter::successors(Some(ix), |&i| self.nodes[i].parent)
    }

    /// Opens or closes `ix`; `true` when its children must be asked for
    /// (it is then marked as loading).
    pub fn toggle(&mut self, ix: usize) -> bool {
        if self.nodes.get(ix).is_some_and(|node| node.expanded) {
            if self.ancestors(self.selected).any(|p| p == ix) {
                self.selected = ix;
            }
            self.nodes[ix].expanded = false;
            false
        } else {
            self.expand(ix)
        }
    }

    /// Opens `ix`; `true` when its children must be asked for.
    pub fn expand(&mut self, ix: usize) -> bool {
        let Some(node) = self.nodes.get_mut(ix) else {
            return false;
        };
        if node.chevron().is_none() {
            return false;
        }
        node.expanded = true;
        if node.children.is_none() && !node.loading {
            node.loading = true;
            return true;
        }
        false
    }

    /// The answer for `ix`'s children.
    pub fn loaded(&mut self, ix: usize, calls: Vec<Call>) {
        if !self.nodes.get(ix).is_some_and(|node| node.loading) {
            return;
        }
        let mut children = Vec::new();
        for call in calls {
            let repeat = self
                .ancestors(ix)
                .any(|p| self.nodes[p].item.same(&call.item));
            self.nodes.push(Node {
                item: call.item,
                sites: call.sites,
                parent: Some(ix),
                children: None,
                expanded: false,
                loading: false,
                repeat,
            });
            children.push(self.nodes.len() - 1);
        }
        let node = &mut self.nodes[ix];
        node.children = Some(children);
        node.loading = false;
    }

    /// The asking failed: `ix` is shown with no children.
    pub fn failed(&mut self, ix: usize, error: LoadError) {
        if ix == 0 && self.nodes[ix].loading {
            self.failure = Some(error);
        }
        self.loaded(ix, Vec::new());
    }

    fn call_sites(&self, ix: usize) -> impl Iterator<Item = (&Uri, LspRange)> {
        let node = &self.nodes[ix];
        let caller = match (self.direction, node.parent) {
            (Direction::Callees, Some(parent)) => &self.nodes[parent],
            _ => node,
        };
        node.sites.iter().map(move |site| (&caller.item.uri, *site))
    }

    /// Where a row's click goes: the first call site, else the function's name.
    pub fn jump(&self, ix: usize) -> Option<(Uri, LspRange)> {
        let node = self.nodes.get(ix)?;
        let (uri, range) = self
            .call_sites(ix)
            .next()
            .unwrap_or((&node.item.uri, node.item.selection));
        Some((uri.clone(), range))
    }

    /// The header's words.
    pub fn title(&self) -> String {
        format!("{} of {}", self.direction.noun(), self.root().name)
    }
}

fn file_name(item: &Item) -> String {
    item.path
        .as_deref()
        .and_then(Path::file_name)
        .map(|n| n.to_string_lossy().to_string())
        // A place that is no file (a class inside a jar, as a server
        // names a library's type): the last name of its URI.
        .unwrap_or_else(|| {
            let uri = item.uri.as_str();
            let tail = uri.rsplit(['/', '!']).next().unwrap_or(uri);
            tail.to_string()
        })
}

/// A row's place: the file's name and the 1-based line of the function.
pub fn place(item: &Item) -> String {
    format!("{}:{}", file_name(item), item.selection.start.line + 1)
}

/// The Symbols tool's badge for a server's symbol kind, `None` for a kind
/// that has none there (a file, a string; `Null`, which one server gives a
/// type that does not declare the method a hierarchy is about): the row
/// then keeps the icon's room empty.
pub fn badge_kind(kind: weep_lsp::lsp_types::SymbolKind) -> Option<weep_syntax::SymbolKind> {
    use weep_lsp::lsp_types::SymbolKind as K;
    use weep_syntax::SymbolKind as B;
    Some(match kind {
        K::CLASS => B::Class,
        K::INTERFACE => B::Trait,
        K::STRUCT => B::Struct,
        K::ENUM => B::Enum,
        K::ENUM_MEMBER => B::Variant,
        K::FUNCTION => B::Function,
        K::METHOD | K::CONSTRUCTOR | K::OPERATOR => B::Method,
        K::FIELD | K::PROPERTY => B::Field,
        K::CONSTANT => B::Constant,
        K::VARIABLE => B::Variable,
        K::MODULE | K::NAMESPACE | K::PACKAGE => B::Module,
        K::TYPE_PARAMETER | K::OBJECT => B::Type,
        _ => return None,
    })
}

/// What the tool asks of the workspace.
#[derive(Clone, Debug)]
pub enum HierarchyEvent {
    /// Ask for `node`'s callers or callees.
    Load {
        node: usize,
        /// Boxed: an item is far larger than the other variant.
        item: Box<Item>,
        direction: Direction,
    },
    /// Open the server's document at its `range`: a file, or a document
    /// of the server's own scheme (a library's type).
    Open(Uri, LspRange),
}

/// The tree's indent per level in the tui skin, in cells (the Debug tool's).
const TUI_INDENT: usize = 2;

pub struct HierarchyTool {
    shell: ToolShell,
    /// The workspace's folder.
    root: PathBuf,
    tree: Option<HierarchyTree>,
    /// Bumped with each new tree: an answer for an older one is dropped.
    pub generation: u64,
    scroll: ScrollHandle,
    tui_scroll: RowScroll,
    last_cursor: Option<usize>,
    /// The tree is a type's subtypes as first shown: with none, its
    /// supertypes are shown instead.
    fallback: bool,
}

impl EventEmitter<ToolEvent> for HierarchyTool {}
impl EventEmitter<HierarchyEvent> for HierarchyTool {}

impl Focusable for HierarchyTool {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.shell.focus_handle()
    }
}

/// The tool with nothing to show.
fn nothing() -> EmptyState {
    EmptyState {
        icon: "weep/hierarchy",
        glyph: "≡",
        title: "Hierarchy",
        description:
            "Place the caret on a function and run Call Hierarchy to see its callers and callees, or on a type and run Type Hierarchy to see its supertypes and subtypes",
        button: None,
    }
}

impl HierarchyTool {
    pub fn new(root: PathBuf, _window: &mut Window, cx: &mut Context<Self>) -> Self {
        HierarchyTool {
            shell: ToolShell::new(cx),
            root,
            tree: None,
            generation: 0,
            scroll: ScrollHandle::new(),
            tui_scroll: RowScroll::default(),
            last_cursor: None,
            fallback: false,
        }
    }

    /// The focus, the tui grid and the tui scroll bars (`rust_tools.rs`).
    pub fn shell(&self) -> &ToolShell {
        &self.shell
    }

    /// Shows the tree of `item`'s calls and asks for its first level.
    pub fn show(&mut self, item: Item, direction: Direction, cx: &mut Context<Self>) {
        self.fallback = false;
        self.generation += 1;
        self.tree = Some(HierarchyTree::new(item.clone(), direction));
        self.last_cursor = None;
        cx.emit(HierarchyEvent::Load {
            node: 0,
            item: Box::new(item),
            direction,
        });
        cx.notify();
    }

    /// Shows a type's hierarchy: its subtypes, and when it has none its
    /// supertypes.
    pub fn show_types(&mut self, item: Item, cx: &mut Context<Self>) {
        self.show(item, Direction::Subtypes, cx);
        self.fallback = true;
    }

    /// The answer for `node`'s children.
    pub fn loaded(
        &mut self,
        generation: u64,
        node: usize,
        calls: Result<Vec<Call>, LoadError>,
        cx: &mut Context<Self>,
    ) {
        if generation != self.generation {
            return;
        }
        if std::mem::take(&mut self.fallback) && calls.as_ref().is_ok_and(|c| c.is_empty()) {
            if let Some(item) = self.tree.as_ref().map(|t| t.root().clone()) {
                self.show(item, Direction::Supertypes, cx);
                if let Some(tree) = &mut self.tree {
                    tree.other_empty = true;
                }
                return;
            }
        }
        if let Some(tree) = &mut self.tree {
            match calls {
                Ok(calls) => tree.loaded(node, calls),
                Err(error) => tree.failed(node, error),
            }
            cx.notify();
        }
    }

    fn switch_direction(&mut self, cx: &mut Context<Self>) {
        if let Some(tree) = &self.tree {
            let item = tree.root().clone();
            let direction = tree.direction.other();
            self.show(item, direction, cx);
        }
    }

    fn toggle(&mut self, ix: usize, cx: &mut Context<Self>) {
        let Some(tree) = &mut self.tree else { return };
        if tree.toggle(ix) {
            let (item, direction) = (tree.nodes[ix].item.clone(), tree.direction);
            cx.emit(HierarchyEvent::Load {
                node: ix,
                item: Box::new(item),
                direction,
            });
        }
        cx.notify();
    }

    fn open(&mut self, ix: usize, cx: &mut Context<Self>) {
        if let Some((uri, range)) = self.tree.as_ref().and_then(|t| t.jump(ix)) {
            cx.emit(HierarchyEvent::Open(uri, range));
        }
    }

    fn click(&mut self, node: usize, count: usize, cx: &mut Context<Self>) {
        let Some(tree) = &mut self.tree else { return };
        tree.selected = node;
        if count >= 2 {
            self.toggle(node, cx);
        } else {
            self.open(node, cx);
            cx.notify();
        }
    }

    fn row_menu(
        &mut self,
        ix: usize,
        at: impl Into<Origin>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(tree) = &mut self.tree else { return };
        self.shell.focus_handle().focus(window, cx);
        tree.selected = ix;
        let generation = self.generation;
        let tool = cx.entity();
        let mut entries = vec![
            MenuEntry::custom(tree.direction.switch_label(), move |_, cx| {
                tool.update(cx, |this, cx| {
                    if this.generation == generation {
                        this.switch_direction(cx);
                    }
                });
            }),
            MenuEntry::Separator,
        ];
        let open = |label: String, uri: &Uri, range: LspRange| {
            let tool = cx.entity();
            let uri = uri.clone();
            MenuEntry::custom(label, move |_, cx| {
                tool.update(cx, |this, cx| {
                    if this.generation == generation {
                        cx.emit(HierarchyEvent::Open(uri.clone(), range));
                    }
                });
            })
        };
        let item = &tree.nodes[ix].item;
        entries.push(open("Go to Definition".into(), &item.uri, item.selection));
        let mut sites = tree.call_sites(ix);
        if tree.nodes[ix].sites.len() > 1 {
            let choices = sites
                .map(|(uri, range)| {
                    let start = range.start;
                    let label = format!("Line {}, column {}", start.line + 1, start.character + 1);
                    open(label, uri, range)
                })
                .collect();
            entries.push(MenuEntry::submenu("Go to Call Site", choices));
        } else if let Some((uri, range)) = sites.next() {
            entries.push(open("Go to Call Site".into(), uri, range));
        }
        cx.emit(ToolEvent::menu(at, entries));
        cx.notify();
    }

    fn right(&mut self, cx: &mut Context<Self>) {
        let Some(tree) = &mut self.tree else { return };
        let ix = tree.selected;
        let node = &tree.nodes[ix];
        if node.chevron() == Some(false) {
            self.toggle(ix, cx);
        } else if let Some(first) = node.children.as_ref().and_then(|c| c.first()) {
            tree.selected = *first;
            cx.notify();
        }
    }

    fn left(&mut self, cx: &mut Context<Self>) {
        let Some(tree) = &mut self.tree else { return };
        let ix = tree.selected;
        let node = &tree.nodes[ix];
        if node.chevron() == Some(true) {
            self.toggle(ix, cx);
        } else if let Some(parent) = node.parent {
            tree.selected = parent;
            cx.notify();
        }
    }
}

impl crate::list::ListKeys for HierarchyTool {
    fn list_page(&self, _: &Window, cx: &App) -> usize {
        crate::list::scroll_page(&self.scroll, cx)
    }
    fn list_len(&mut self, _: &mut Context<Self>) -> usize {
        self.tree.as_ref().map_or(0, |tree| tree.rows().len())
    }
    fn list_cursor(&mut self, _: &mut Context<Self>) -> Option<usize> {
        self.tree.as_ref().map(|tree| tree.cursor(&tree.rows()))
    }
    fn list_set_cursor(&mut self, ix: usize, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(tree) = &mut self.tree {
            tree.selected = tree.rows()[ix].node;
            self.last_cursor = None;
            cx.notify();
        }
    }
    fn list_left(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.left(cx);
    }
    fn list_right(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.right(cx);
    }
    fn list_confirm(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(tree) = &self.tree {
            self.open(tree.selected, cx);
        }
    }
    fn list_context_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if Skin::current(cx) == Skin::Tui {
            cx.propagate();
        } else if let Some(tree) = &self.tree {
            let at = self.shell.anchor.menu(window.mouse_position());
            self.row_menu(tree.selected, at, window, cx);
        }
    }
}

impl Render for HierarchyTool {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let root = crate::list::keys(self.shell.list_root("CallHierarchyTool", cx), cx);
        let Some(tree) = &self.tree else {
            let empty = self.shell.empty(nothing(), cx);
            return root.child(empty);
        };
        let rows = tree.rows();
        let cursor = tree.cursor(&rows);
        let reveal = self.last_cursor.replace(cursor) != Some(cursor);
        let body = if Skin::current(cx) == Skin::Tui {
            if reveal {
                let visible = self.shell.tui_grid().1.saturating_sub(1);
                crate::file_tree::reveal_rows(
                    &mut self.tui_scroll,
                    Some(cursor),
                    rows.len(),
                    visible,
                );
            }
            self.render_tui(rows, window, cx)
        } else {
            if reveal {
                self.scroll.scroll_to_item(cursor);
            }
            let tool = cx.entity();
            gpui::container_query(move |size, window, cx| {
                tool.update(cx, |this, cx| {
                    this.render_fleet(rows, size.width.into(), window, cx)
                })
            })
            .size_full()
            .into_any_element()
        };
        root.child(body)
    }
}

fn row_space(width: f32, depth: usize, name: f32, m: &Metrics) -> (f32, f32) {
    let fixed = 2. * (m.panel_pad_x + m.debug_row_pad + m.icon_size) + 3. * m.debug_chevron_gap;
    let room = (width - fixed).max(0.);
    let indent = (depth as f32 * m.debug_indent).min(room / 3.);
    let text = room - indent;
    (indent, (text - name).clamp(0., text / 2.))
}

impl Node {
    fn location(&self, width: f32) -> gpui::Div {
        let line = self.item.selection.start.line + 1;
        let calls = self.sites.len();
        let mut suffix = format!(":{line}");
        if self.loading {
            suffix.push_str("  loading…");
        }
        let compact = if calls > 1 {
            suffix.push_str(&format!("  {calls} calls"));
            Some(format!(":{line} ×{calls}").into())
        } else if self.loading {
            Some(format!(":{line} …").into())
        } else {
            None
        };
        div()
            .flex()
            .items_center()
            .flex_shrink_0()
            .max_w(px(width))
            .overflow_hidden()
            .child(
                div()
                    .min_w_0()
                    .overflow_hidden()
                    .child(fitted(file_name(&self.item)).middle().vanishing()),
            )
            .child(
                div()
                    .flex_shrink_0()
                    .max_w(px(width))
                    .overflow_hidden()
                    .child(fitted(suffix).compact(compact).middle()),
            )
    }

    fn tooltip(&self, root: &Path) -> String {
        let item = &self.item;
        let line = item.selection.start.line + 1;
        let place = match item.path.as_deref() {
            Some(p) => format!("{}:{line}", p.strip_prefix(root).unwrap_or(p).display()),
            // A server's own document: its address says nothing more.
            None => place(item),
        };
        let mut text = match item.detail.as_deref().map(str::trim) {
            Some(d) if !d.is_empty() && d != item.name => format!("{}\n{d}\n{place}", item.name),
            _ => format!("{}\n{place}", item.name),
        };
        if self.sites.len() > 1 {
            text.push_str(&format!("\n{} calls", self.sites.len()));
        }
        text
    }
}

impl HierarchyTool {
    fn render_fleet(
        &mut self,
        rows: Vec<Row>,
        width: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = cx.global::<Theme>().clone();
        let m = *cx.global::<Metrics>();
        let tree = self.tree.as_ref().expect("a tree");
        let focused = self.shell.focus_handle().is_focused(window);
        let entity = cx.entity();
        let switch = entity.clone();
        let name_room = theme.ui_text_width("000…000", window).ceil() + m.debug_chevron_gap;
        let title = tree.title();
        let other = SharedString::from(tree.direction.switch_label());
        let heading = theme.ui_text_width(&format!("{} of ", tree.direction.noun()), window);
        let title_room = width
            - 2. * (m.panel_pad_x + m.debug_section_pad_x + m.debug_row_pad)
            - m.breakpoints_count_gap
            - theme.ui_text_width(&other, window).ceil();
        let stacked =
            title_room < heading + name_room && title_room < theme.ui_text_width(&title, window);
        let header = div()
            .flex_shrink_0()
            .mt(px(m.breakpoints_top))
            .mx(px(m.panel_pad_x))
            .px(px(m.debug_section_pad_x))
            .flex()
            .when(stacked, |d| d.flex_col().items_end())
            .when(!stacked, |d| {
                d.items_center().gap(px(m.breakpoints_count_gap))
            })
            .child(
                div()
                    .id("hierarchy-title")
                    .tooltip(Tooltip::text(title.clone()))
                    .h(px(m.breakpoints_header))
                    .line_height(px(m.breakpoints_header))
                    .min_w_0()
                    .when(stacked, |d| d.w_full())
                    .when(!stacked, |d| d.flex_1())
                    .overflow_hidden()
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_color(theme.text_primary)
                    .child(fitted(title).middle()),
            )
            .child(
                div()
                    .id(other.clone())
                    .tooltip(Tooltip::text(other.clone()))
                    .flex_shrink_0()
                    .max_w_full()
                    .h(px(m.breakpoints_header))
                    .line_height(px(m.breakpoints_header))
                    .overflow_hidden()
                    .px(px(m.debug_row_pad))
                    .rounded(px(m.tree_row_radius))
                    .cursor_pointer()
                    .text_color(theme.text_secondary)
                    .hover(|s| s.bg(theme.list_bg_hovered))
                    .child(fitted(other).compact(Some(tree.direction.other().noun().into())))
                    .on_click(move |_, _, cx| {
                        switch.update(cx, |this, cx| this.switch_direction(cx));
                    }),
            );
        let children: Vec<AnyElement> = rows
            .iter()
            .map(|row| {
                let node = &tree.nodes[row.node];
                let is_selected = row.node == tree.selected;
                let click = entity.clone();
                let chevron_click = entity.clone();
                let menu = entity.clone();
                let node_ix = row.node;
                let chevron = div()
                    .id(ElementId::NamedInteger(
                        "hierarchy-chevron".into(),
                        node_ix as u64,
                    ))
                    .w(px(m.icon_size))
                    .h_full()
                    .flex()
                    .items_center()
                    .flex_shrink_0()
                    .when_some(row.chevron, |d, open| {
                        d.child(icon(
                            if open {
                                "expui/general/chevronDown"
                            } else {
                                "expui/general/chevronRight"
                            },
                            m.icon_size,
                            theme.icon_primary,
                        ))
                        .on_click(move |_, _, cx| {
                            cx.stop_propagation();
                            chevron_click.update(cx, |this, cx| this.toggle(node_ix, cx));
                        })
                    });
                let (indent, detail) = row_space(width, row.depth, name_room, &m);
                div()
                    .id(ElementId::NamedInteger(
                        "hierarchy-row".into(),
                        node_ix as u64,
                    ))
                    .h(px(m.tree_row_height))
                    .flex_shrink_0()
                    .relative()
                    .py(px(m.tree_row_inset))
                    .tooltip(Tooltip::text(node.tooltip(&self.root)))
                    .on_mouse_down(MouseButton::Right, move |e, window, cx| {
                        menu.update(cx, |this, cx| {
                            this.row_menu(node_ix, e.position, window, cx)
                        });
                    })
                    .on_click(move |e, _, cx| {
                        let count = e.click_count();
                        click.update(cx, |this, cx| this.click(node_ix, count, cx));
                    })
                    .when(is_selected, |d| d.child(self.shell.anchor.child()))
                    .child(
                        div()
                            .size_full()
                            .pl(px(m.debug_row_pad + indent))
                            .pr(px(m.debug_row_pad))
                            .flex()
                            .items_center()
                            .gap(px(m.debug_chevron_gap))
                            .rounded(px(m.tree_row_radius))
                            .cursor_pointer()
                            .whitespace_nowrap()
                            .overflow_hidden()
                            .when(is_selected && focused, |d| d.bg(theme.list_bg_focused))
                            .when(is_selected && !focused, |d| d.bg(theme.list_bg_selected))
                            .when(!is_selected, |d| d.hover(|s| s.bg(theme.list_bg_hovered)))
                            .child(chevron)
                            .child(match badge_kind(node.item.kind) {
                                Some(kind) => crate::structure_tool::badge(kind, &m, &theme),
                                None => div().size(px(m.icon_size)).flex_shrink_0(),
                            })
                            .child(
                                div()
                                    .min_w_0()
                                    .flex_1()
                                    .overflow_hidden()
                                    .text_color(theme.list_text)
                                    .child(fitted(node.item.name.clone()).middle()),
                            )
                            .child(node.location(detail).text_color(theme.list_text_secondary)),
                    )
                    .into_any_element()
            })
            .collect();
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(header)
            .child(
                div()
                    .id("hierarchy-list")
                    .flex_1()
                    .min_h_0()
                    .px(px(m.panel_pad_x))
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .flex()
                    .flex_col()
                    .children(children)
                    .children(tree.note().map(|note| {
                        div()
                            .id("hierarchy-note")
                            .tooltip(Tooltip::text(note.clone()))
                            .h(px(m.tree_row_height))
                            .line_height(px(m.tree_row_height))
                            .flex_shrink_0()
                            .px(px(m.debug_row_pad))
                            .overflow_hidden()
                            .text_color(theme.list_text_secondary)
                            .child(fitted(note).middle())
                    }))
                    .child(crate::scrollbar::top_fade(&self.scroll, &theme, &m)),
            )
            .into_any_element()
    }

    fn render_tui(
        &mut self,
        rows: Vec<Row>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = cx.global::<Theme>().clone();
        let cell = Cell::current(cx);
        let (cols, grid_rows) = self.shell.tui_grid();
        let tree = self.tree.as_ref().expect("a tree");
        let focused = self.shell.focus_handle().is_focused(window);
        let entity = cx.entity();
        let visible = grid_rows.saturating_sub(1);
        let total = rows.len();
        self.tui_scroll.top = self.tui_scroll.top.min(total.saturating_sub(visible));
        let top = self.tui_scroll.top;
        let other = format!("[{}]", tree.direction.other().noun());
        let switch = entity.clone();
        let title_room = cols.saturating_sub(Cell::text_cols(&other) + 3);
        let header = div()
            .h(px(cell.h))
            .w(cell.cols(cols))
            .flex_shrink_0()
            .flex()
            .whitespace_nowrap()
            .overflow_hidden()
            .child(div().w(px(cell.w)).flex_shrink_0())
            .child(
                div()
                    .text_color(theme.text_primary)
                    .child(SharedString::from(skin::fit_text(
                        &tree.title(),
                        title_room,
                    ))),
            )
            .child(div().flex_1())
            .child(
                div()
                    .id("hierarchy-switch")
                    .text_color(theme.text_secondary)
                    .cursor_pointer()
                    .hover(|s| s.bg(theme.list_bg_hovered))
                    .child(SharedString::from(other))
                    .on_click(move |_, _, cx| {
                        switch.update(cx, |this, cx| this.switch_direction(cx));
                    }),
            )
            .child(div().w(px(cell.w)).flex_shrink_0());
        let children: Vec<AnyElement> = rows
            .iter()
            .enumerate()
            .skip(top)
            .take(visible)
            .map(|(ix, row)| {
                let node = &tree.nodes[row.node];
                let node_ix = row.node;
                let is_selected = node_ix == tree.selected;
                let click = entity.clone();
                let indent = 1 + row.depth * TUI_INDENT;
                let glyph = match row.chevron {
                    Some(true) => "▾ ",
                    Some(false) => "▸ ",
                    None => "  ",
                };
                let badge = badge_kind(node.item.kind)
                    .map(|kind| crate::structure_tool::badge_cell(kind, &theme));
                let room = cols.saturating_sub(indent + 2 + 2 + 1);
                let name = skin::fit_text(&node.item.name, room);
                let mut secondary = place(&node.item);
                if node.loading {
                    secondary.push_str(" loading…");
                }
                let secondary =
                    skin::fit_text(&secondary, room.saturating_sub(Cell::text_cols(&name) + 1));
                div()
                    .id(ElementId::NamedInteger(
                        "hierarchy-row".into(),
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
                    .on_click(move |e, _, cx| {
                        let count = e.click_count();
                        click.update(cx, |this, cx| this.click(node_ix, count, cx));
                    })
                    .child(div().w(cell.cols(indent)).flex_shrink_0())
                    .child(
                        div()
                            .w(cell.cols(2))
                            .flex_shrink_0()
                            .text_color(theme.icon_primary)
                            .child(glyph),
                    )
                    .child(
                        div()
                            .w(cell.cols(2))
                            .flex_shrink_0()
                            .when_some(badge, |d, (letter, colour)| {
                                d.text_color(colour).child(letter)
                            }),
                    )
                    .child(
                        div()
                            .text_color(theme.list_text)
                            .child(SharedString::from(name)),
                    )
                    .when(!secondary.is_empty(), |d| {
                        d.child(
                            div()
                                .text_color(theme.list_text_secondary)
                                .child(SharedString::from(format!(" {secondary}"))),
                        )
                    })
                    .into_any_element()
            })
            .collect();
        let mut children = children;
        // The note takes the row under the root where there is one.
        if let Some(note) = tree.note().filter(|_| total < visible) {
            children.push(
                div()
                    .h(px(cell.h))
                    .w(cell.cols(cols))
                    .flex_shrink_0()
                    .flex()
                    .whitespace_nowrap()
                    .overflow_hidden()
                    .child(div().w(cell.cols(1 + TUI_INDENT + 2)).flex_shrink_0())
                    .child(
                        div()
                            .text_color(theme.list_text_secondary)
                            .child(SharedString::from(skin::fit_text(
                                &note,
                                cols.saturating_sub(TUI_INDENT + 4),
                            ))),
                    )
                    .into_any_element(),
            );
        }
        div()
            .flex()
            .flex_col()
            .child(header)
            .child(tui_list(
                "hierarchy-list",
                &entity,
                |this: &mut HierarchyTool| &mut this.tui_scroll,
                top,
                total,
                cols,
                visible,
                div()
                    .flex()
                    .flex_col()
                    .children(children)
                    .into_any_element(),
                cell,
                &self.shell.tui_bars(),
            ))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn uri(file: &str) -> Uri {
        address(file).parse().unwrap()
    }

    /// A file's address as a server may spell it: a drive's letter is a
    /// capital here, and `weep_lsp::uri` writes a small one.
    fn address(file: &str) -> String {
        format!("file:///{}/{file}", SRC.trim_start_matches('/'))
    }

    /// The fixtures' folder as this platform spells an absolute path: a
    /// file URI has no path on Windows without a drive.
    const SRC: &str = if cfg!(windows) { "C:/w/src" } else { "/w/src" };

    fn src(file: &str) -> PathBuf {
        PathBuf::from(format!("{SRC}/{file}"))
    }

    fn item(name: &str, file: &str, line: u32) -> Item {
        let uri = address(file);
        let r =
            json!({"start": {"line": line, "character": 3}, "end": {"line": line, "character": 7}});
        weep_lsp::hierarchy::items(&json!([{"name": name, "kind": 12,
            "uri": uri, "range": r, "selectionRange": r}]))
        .remove(0)
    }

    fn site(line: u32) -> LspRange {
        serde_json::from_value(
            json!({"start": {"line": line, "character": 4}, "end": {"line": line, "character": 8}}),
        )
        .unwrap()
    }

    #[test]
    fn the_switch_names_the_destination_in_both_directions() {
        for (start, destination) in [
            (Direction::Callers, "Show Callees"),
            (Direction::Callees, "Show Callers"),
            (Direction::Supertypes, "Show Subtypes"),
            (Direction::Subtypes, "Show Supertypes"),
        ] {
            assert_eq!(start.switch_label(), destination);
            assert_ne!(start.switch_label(), start.other().switch_label());
        }
    }

    #[test]
    fn callers_open_level_by_level_and_stop_at_recursion() {
        let fact = item("fact", "main.rs", 15);
        let mut tree = HierarchyTree::new(fact.clone(), Direction::Callers);
        assert_eq!(tree.title(), "Callers of fact");
        // The root waits for its first level.
        assert!(tree.nodes[0].loading);
        tree.loaded(
            0,
            vec![
                Call {
                    item: fact.clone(),
                    sites: vec![site(19)],
                },
                Call {
                    item: item("helper", "lib.rs", 22),
                    sites: vec![site(23), site(24)],
                },
            ],
        );
        let rows = tree.rows();
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[0].chevron, Some(true));
        // `fact` calling itself is not opened again.
        assert_eq!(rows[1].chevron, None);
        assert!(!tree.toggle(rows[1].node));
        // `helper` is asked for once.
        let helper = rows[2].node;
        assert_eq!(rows[2].chevron, Some(false));
        assert!(tree.toggle(helper));
        assert!(!tree.expand(helper), "already loading");
        tree.loaded(
            helper,
            vec![Call {
                item: item("main", "main.rs", 30),
                sites: vec![site(31)],
            }],
        );
        assert_eq!(tree.rows().len(), 4);
        assert_eq!(tree.rows()[3].depth, 2);
        // Closed, its children hide; opened again, nothing is asked.
        assert!(!tree.toggle(helper));
        assert_eq!(tree.rows().len(), 3);
        assert!(!tree.toggle(helper));
        assert_eq!(tree.rows().len(), 4);
        // A caller's site is in its own file.
        assert_eq!(tree.jump(helper), Some((uri("lib.rs"), site(23))));
        // The root jumps to its name.
        assert_eq!(tree.jump(0).unwrap().1.start.line, 15);
    }

    #[test]
    fn a_late_branch_keeps_the_selected_sibling_and_folding_keeps_its_parent() {
        let mut tree = HierarchyTree::new(item("root", "lib.rs", 0), Direction::Callers);
        let caller = |name, line| Call {
            item: item(name, "main.rs", line),
            sites: vec![site(line + 1)],
        };
        tree.loaded(0, vec![caller("first", 10), caller("second", 20)]);
        let first = tree.rows()[1].node;
        assert!(tree.toggle(first));
        tree.selected = tree.rows()[2].node;
        tree.loaded(first, vec![caller("child", 30)]);
        assert_eq!(tree.cursor(&tree.rows()), 3);
        assert_eq!(tree.jump(tree.selected), Some((uri("main.rs"), site(21))));
        tree.toggle(first);
        assert_eq!(tree.cursor(&tree.rows()), 2);
        tree.toggle(first);
        tree.selected = tree.rows()[2].node;
        tree.loaded(first, Vec::new());
        assert_eq!(tree.cursor(&tree.rows()), 2);
        assert_eq!(tree.jump(tree.selected), Some((uri("main.rs"), site(31))));
        tree.toggle(first);
        assert_eq!(tree.cursor(&tree.rows()), 1);
        assert_eq!(tree.jump(tree.selected), Some((uri("main.rs"), site(11))));
    }

    #[test]
    fn narrow_rows_leave_room_for_the_name_and_line_even_in_deep_branches() {
        for (width, zoom) in [(468., 1.55), (397., 2.)] {
            let m = Metrics::at(zoom);
            let name = 64. * zoom;
            let (first, _) = row_space(width, 1, name, &m);
            assert_eq!(first, m.debug_indent);
            let (deep, detail) = row_space(width, 20, name, &m);
            assert!(deep >= first);
            assert!(detail >= 20. * zoom);
            let end = 2. * (m.panel_pad_x + m.debug_row_pad + m.icon_size)
                + 3. * m.debug_chevron_gap
                + deep
                + name
                + detail;
            assert!(end <= width);
        }
    }

    #[test]
    fn a_tooltip_names_the_function_even_if_the_server_only_sends_its_package() {
        let mut function = item("prepareShipmentToStoreNumber022", "list.go", 29);
        function.detail = Some("shipping".into());
        let tree = HierarchyTree::new(function, Direction::Callers);
        let root = Path::new(SRC);
        assert_eq!(
            tree.nodes[0].tooltip(root),
            "prepareShipmentToStoreNumber022\nshipping\nlist.go:30"
        );
    }

    #[test]
    fn a_callees_site_is_in_its_callers_file() {
        let main = item("main", "main.rs", 30);
        let mut tree = HierarchyTree::new(main, Direction::Callees);
        tree.loaded(
            0,
            vec![Call {
                item: item("helper", "lib.rs", 22),
                sites: vec![site(31), site(38)],
            }],
        );
        assert_eq!(tree.jump(1), Some((uri("main.rs"), site(31))));
        assert_eq!(tree.call_sites(1).nth(1), Some((&uri("main.rs"), site(38))));
        assert_eq!(
            tree.nodes[1].tooltip(Path::new(SRC)),
            "helper\nlib.rs:23\n2 calls"
        );
        // A failed level shows as empty, without a chevron.
        tree.expand(1);
        tree.failed(1, LoadError::Failed);
        assert_eq!(tree.rows()[1].chevron, None);
        assert_eq!(place(tree.root()), "main.rs:31");
        assert_eq!(Direction::Callers.other(), Direction::Callees);
    }

    #[test]
    fn a_types_tree_switches_between_supertypes_and_subtypes() {
        let square = item("Square", "square.ts", 1);
        let mut tree = HierarchyTree::new(square.clone(), Direction::Supertypes);
        assert_eq!(tree.title(), "Supertypes of Square");
        assert_eq!(tree.direction.other(), Direction::Subtypes);
        assert_eq!(Direction::Subtypes.other(), Direction::Supertypes);
        assert_eq!(Direction::Subtypes.noun(), "Subtypes");
        let types = |names: &[(&str, u32)]| -> Vec<Call> {
            let rows = names.iter().map(|(name, line)| Call {
                item: item(name, "shapes.ts", *line),
                sites: Vec::new(),
            });
            rows.collect()
        };
        tree.loaded(0, types(&[("Base", 4)]));
        assert!(tree.toggle(1));
        // A server answering the type itself among its supertypes ends
        // the branch there.
        let mut above = types(&[("Shape", 0)]);
        above.push(Call {
            item: square,
            sites: Vec::new(),
        });
        tree.loaded(1, above);
        let rows = tree.rows();
        assert_eq!(rows.len(), 4);
        assert_eq!(rows[2].depth, 2);
        assert_eq!(rows[3].chevron, None);
        // A type's row opens the type's name, in its own file.
        let (uri, range) = tree.jump(2).unwrap();
        assert_eq!(weep_lsp::path(&uri).unwrap(), src("shapes.ts"));
        assert_eq!(range.start.line, 0);
        // An interface with nothing above: no chevron once asked.
        tree.expand(2);
        tree.loaded(2, Vec::new());
        assert_eq!(tree.rows()[2].chevron, None);
    }

    /// 2026-12-24, from what the real servers answer (JDT LS, clangd,
    /// gopls, the Kotlin server).
    #[test]
    fn a_root_with_nothing_below_says_so_and_a_kind_has_its_badge() {
        let leaf = item("Square", "Square.java", 2);
        let mut tree = HierarchyTree::new(leaf.clone(), Direction::Subtypes);
        // Not before the answer.
        assert_eq!(tree.note(), None);
        tree.loaded(0, Vec::new());
        assert_eq!(tree.note().as_deref(), Some("No subtypes of Square"));
        let mut tree = HierarchyTree::new(leaf.clone(), Direction::Supertypes);
        tree.other_empty = true;
        tree.loaded(0, Vec::new());
        assert_eq!(
            tree.note().as_deref(),
            Some("No subtypes or supertypes of Square")
        );
        let mut tree = HierarchyTree::new(leaf.clone(), Direction::Callers);
        tree.failed(0, LoadError::Failed);
        assert_eq!(tree.note().as_deref(), Some("Could not load callers"));
        let mut tree = HierarchyTree::new(leaf.clone(), Direction::Callees);
        tree.failed(0, LoadError::Unsupported);
        assert_eq!(
            tree.note().as_deref(),
            Some("Server does not provide callees")
        );
        // A root with rows has no note, nor a deeper node's failure.
        let mut tree = HierarchyTree::new(leaf.clone(), Direction::Supertypes);
        tree.loaded(
            0,
            vec![Call {
                item: item("Base", "Base.java", 2),
                sites: Vec::new(),
            }],
        );
        tree.expand(1);
        tree.failed(1, LoadError::Failed);
        assert_eq!(tree.note(), None);

        use weep_lsp::lsp_types::SymbolKind as K;
        use weep_syntax::SymbolKind as B;
        assert_eq!(badge_kind(K::CLASS), Some(B::Class));
        assert_eq!(badge_kind(K::INTERFACE), Some(B::Trait));
        // clangd's kind for a `struct`, gopls' for a named type.
        assert_eq!(badge_kind(K::STRUCT), Some(B::Struct));
        assert_eq!(badge_kind(K::FUNCTION), Some(B::Function));
        assert_eq!(badge_kind(K::METHOD), Some(B::Method));
        // JDT LS' kind for a type that does not declare the method.
        assert_eq!(badge_kind(K::NULL), None);
        assert_eq!(badge_kind(K::FILE), None);

        // A library's type inside a jar has no path: the URI's last name.
        let mut any = leaf;
        any.path = None;
        any.uri = "jar:///opt/k/lib/util-8.jar!/kotlin/kotlin.kotlin_builtins"
            .parse()
            .unwrap();
        assert_eq!(place(&any), "kotlin.kotlin_builtins:3");
    }
}
