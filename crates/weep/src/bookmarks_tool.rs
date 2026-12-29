//! The Bookmarks tool (M12): the workspace's bookmarks (`bookmarks.rs`)
//! grouped by file, in path order, each file's in line order. Fleet has no
//! bookmarks, so the form is made of the Search tool's rows, which Fleet's
//! own list of places in files is: a file row (chevron, the file's icon,
//! its name in semibold, its folder in `text.secondary`, the count's
//! badge), then a row per bookmark indented as a match row: expui's
//! bookmark in `icon.background.yellow` and, as both IDEs' tools read
//! (the live pass), `line: text` or `line: description`. A bookmark whose
//! line was deleted stays, greyed (`text.tertiary`, no icon colour) with
//! its line's old text, until undo brings it back or it is deleted.
//! Without bookmarks, Fleet's empty tool.
//!
//! Both IDEs: a double click or Enter goes to the line, Delete removes,
//! F2 and the row menu's "Rename Bookmark" give the description (here in
//! place in WEEP's field: Enter keeps it, Escape drops the change, an empty
//! one clears it). A click selects; a click on a file row's chevron folds
//! it. Keys (context `BookmarksTool`): arrows move, Left and Right fold and
//! unfold a file. Words and sizes are estimates (`docs/fleet-probe.md`).
//!
//! The tui skin: `▾ ◆ name  dir  2` per file, `  ■ 12: text` per bookmark
//! (an invalid one dim), the selected row filled; the field after the
//! line's number while renaming.
//!
//! The leftovers (2026-12-24). A bookmark with a mnemonic shows it where
//! the icon is: WEEP's chip ([`mnemonic_chip`]: the character on the
//! bookmark's yellow), in the tui skin the character on a yellow cell.
//! Lists (`bookmarks::Lists`): while the workspace has its first list
//! alone the tool is as above. With a second one each list is a foldable
//! row over its files (the folder icon, its name in semibold, "default"
//! after the default one's, the count's badge; tui `▾ ≡ name  default  3`),
//! the files and bookmarks one step further in. F2 on a list's row renames
//! it in place, Delete deletes it (the workspace asks when it holds
//! bookmarks); the rows' menus hold New List, Rename List, Set as Default
//! List, Delete List and, on a bookmark, Move to List. A new list's name is
//! typed in a row of its own at the end. What the rows are is [`rows`].

use crate::actions::PopupCancel;
use crate::assets::{file_icon, icon};
use crate::bookmarks::{row_text, BookmarkList, BookmarkStore, FileBookmarks};
use crate::empty_state::EmptyState;
use crate::git_tool::tui_list;
use crate::input::{InputEvent, TextInput};
use crate::menu::{MenuEntry, MenuItem};
use crate::rust_tools::ToolShell;
use crate::skin::{self, Cell, RowScroll, Skin};
use crate::theme::{Metrics, Theme};
use gpui::{
    div, prelude::*, px, AnyElement, App, Context, ElementId, Entity, EventEmitter, FocusHandle,
    Focusable, FontWeight, KeyBinding, MouseButton, Pixels, Point, Render, ScrollHandle,
    SharedString, Subscription, Window,
};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::SystemTime;

gpui::actions!(bookmarks_tool, [DeleteBookmark, RenameBookmark]);

/// What the tool asks of the workspace.
pub enum BookmarksToolEvent {
    /// Go to the line, the editor taking the focus.
    Open { path: PathBuf, line: usize },
    /// A row's menu at a window position.
    Menu {
        at: Point<Pixels>,
        entries: Rc<RefCell<Vec<MenuEntry>>>,
    },
    /// Delete this list; the workspace asks first when it holds bookmarks.
    DeleteList { id: u64 },
}

/// A line's text from an open document (the workspace sets it; the disk
/// otherwise).
pub type LineSource = Rc<dyn Fn(&Path, usize, &App) -> Option<String>>;

/// A row's identity across changes.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct RowKey {
    /// The list's id; 0 while lists do not show.
    pub list: u64,
    /// The file, for a file's row and a bookmark's.
    pub path: Option<PathBuf>,
    /// The bookmark's id (`Bookmark::id`, `Invalid::id`).
    pub mark: Option<u64>,
}

impl RowKey {
    fn list(list: u64) -> RowKey {
        RowKey {
            list,
            path: None,
            mark: None,
        }
    }

    fn file(list: u64, path: &Path) -> RowKey {
        RowKey {
            list,
            path: Some(path.to_path_buf()),
            mark: None,
        }
    }
}

/// One row of the list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Row {
    /// A list, shown only while the workspace has more than one.
    List {
        id: u64,
        name: String,
        count: usize,
        folded: bool,
        /// New bookmarks go to it.
        default: bool,
    },
    File {
        list: u64,
        path: PathBuf,
        name: String,
        /// The folder relative to the root; `None` at the root.
        dir: Option<String>,
        count: usize,
        folded: bool,
        /// Under a list's row: one step further in.
        nested: bool,
    },
    Mark {
        list: u64,
        path: PathBuf,
        /// The bookmark's id (`Bookmark::id`, `Invalid::id`).
        id: u64,
        line: usize,
        /// `line: description`, else `line: text`.
        text: String,
        /// Its line was deleted.
        invalid: bool,
        mnemonic: Option<char>,
        nested: bool,
    },
    /// The field a new list's name is typed in, after every other row.
    NewList,
}

impl Row {
    pub fn key(&self) -> RowKey {
        match self {
            Row::List { id, .. } => RowKey::list(*id),
            Row::File { list, path, .. } => RowKey::file(*list, path),
            Row::Mark { list, path, id, .. } => RowKey {
                list: *list,
                path: Some(path.clone()),
                mark: Some(*id),
            },
            Row::NewList => RowKey::list(u64::MAX),
        }
    }
}

/// A workspace's lists as the tool groups by them (`bookmarks::Lists`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Groups {
    pub lists: Vec<BookmarkList>,
    /// The default list's id.
    pub default: u64,
    /// Whether lists show: false with the first list alone.
    pub shown: bool,
}

impl Groups {
    /// The workspace's first list alone, unshown.
    pub fn one() -> Groups {
        Groups {
            lists: vec![BookmarkList {
                id: 0,
                name: String::new(),
            }],
            default: 0,
            shown: false,
        }
    }

    /// The list a bookmark in the lists `ids` is shown in.
    fn resolve(&self, ids: &[u64]) -> u64 {
        crate::bookmarks::resolve(&self.lists, ids)
    }
}

/// The rows for `files` (the store's, under `root`). While lists do not
/// show: a file row, then its bookmarks in line order unless folded, the
/// invalid ones among them by the line they were on. While they show: a
/// row per list in the order they were made, with the count of its
/// bookmarks, then unless folded the same rows for the bookmarks in it (a
/// file under each list that holds one of its bookmarks).
pub fn rows(
    files: &[FileBookmarks],
    root: &Path,
    groups: &Groups,
    folded: &HashSet<RowKey>,
    mut text: impl FnMut(&Path, usize) -> Option<String>,
) -> Vec<Row> {
    let mut rows = Vec::new();
    let one = [BookmarkList {
        id: 0,
        name: String::new(),
    }];
    let lists: &[BookmarkList] = if groups.shown { &groups.lists } else { &one };
    for list in lists {
        let within = |ids: &[u64]| !groups.shown || groups.resolve(ids) == list.id;
        if groups.shown {
            let count: usize = files
                .iter()
                .map(|f| {
                    f.valid.iter().filter(|b| within(&b.lists)).count()
                        + f.invalid.iter().filter(|b| within(&b.lists)).count()
                })
                .sum();
            let is_folded = folded.contains(&RowKey::list(list.id));
            rows.push(Row::List {
                id: list.id,
                name: list.name.clone(),
                count,
                folded: is_folded,
                default: list.id == groups.default,
            });
            if is_folded {
                continue;
            }
        }
        for f in files {
            let path = &f.path;
            let mut marks: Vec<Row> = Vec::new();
            for b in f.valid.iter().filter(|b| within(&b.lists)) {
                let line_text = text(path, b.line);
                marks.push(Row::Mark {
                    list: list.id,
                    path: path.clone(),
                    id: b.id,
                    line: b.line,
                    text: row_text(b.line, b.description.as_deref(), line_text.as_deref()),
                    invalid: false,
                    mnemonic: b.mnemonic,
                    nested: groups.shown,
                });
            }
            for b in f.invalid.iter().filter(|b| within(&b.lists)) {
                marks.push(Row::Mark {
                    list: list.id,
                    path: path.clone(),
                    id: b.id,
                    line: b.line,
                    text: row_text(b.line, b.description.as_deref(), Some(&b.text)),
                    invalid: true,
                    mnemonic: b.mnemonic,
                    nested: groups.shown,
                });
            }
            if marks.is_empty() {
                continue;
            }
            let name = path
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_else(|| path.display().to_string());
            let dir = path
                .parent()
                .and_then(|d| d.strip_prefix(root).ok())
                .map(|d| d.to_string_lossy().replace('\\', "/"))
                .filter(|d| !d.is_empty());
            let is_folded = folded.contains(&RowKey::file(list.id, path));
            rows.push(Row::File {
                list: list.id,
                path: path.clone(),
                name,
                dir,
                count: marks.len(),
                folded: is_folded,
                nested: groups.shown,
            });
            if is_folded {
                continue;
            }
            // Stable: a valid one before an invalid one of the same line.
            marks.sort_by_key(|r| match r {
                Row::Mark { line, .. } => *line,
                _ => 0,
            });
            rows.extend(marks);
        }
    }
    rows
}

/// What the field in the list edits.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Editing {
    /// A bookmark's description.
    Description(RowKey),
    /// A list's name.
    ListName(u64),
    /// A list to be made ([`Row::NewList`]).
    NewList,
}

impl Editing {
    /// The row the field is on.
    fn key(&self) -> RowKey {
        match self {
            Editing::Description(key) => key.clone(),
            Editing::ListName(id) => RowKey::list(*id),
            Editing::NewList => Row::NewList.key(),
        }
    }
}

/// WEEP's mark of a bookmark with a mnemonic, where the bookmark's icon
/// is: the character in the background's colour on a rounded square of
/// the bookmark's yellow, in the icon's box (estimates:
/// `docs/fleet-probe.md`, "Bookmarks: mnemonics and lists").
pub fn mnemonic_chip(mnemonic: char, color: gpui::Hsla, theme: &Theme, m: &Metrics) -> gpui::Div {
    div()
        .size(px(m.icon_size))
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_center()
        .child(
            div()
                .size(px(m.icon_size * MNEMONIC_BOX))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(m.icon_size * MNEMONIC_RADIUS))
                .bg(color)
                .text_color(theme.background_primary)
                .text_size(px(m.icon_size * MNEMONIC_FONT))
                .line_height(px(m.icon_size * MNEMONIC_BOX))
                .font_weight(FontWeight::BOLD)
                .child(SharedString::from(mnemonic.to_string())),
        )
}

/// The chip's square, its corner radius and its character's size, as
/// parts of the icon box (estimates; the editor's gutter paints the same).
pub const MNEMONIC_BOX: f32 = 0.875;
pub const MNEMONIC_RADIUS: f32 = 0.1875;
pub const MNEMONIC_FONT: f32 = 0.6875;

fn bind_keys(cx: &mut App) {
    use std::sync::atomic::{AtomicBool, Ordering};
    static BOUND: AtomicBool = AtomicBool::new(false);
    if BOUND.swap(true, Ordering::SeqCst) {
        return;
    }
    cx.bind_keys(bookmark_keys());
}

fn bookmark_keys() -> [KeyBinding; 3] {
    let ctx = Some("BookmarksTool && !Input");
    [
        KeyBinding::new("delete", DeleteBookmark, ctx),
        KeyBinding::new("backspace", DeleteBookmark, ctx),
        KeyBinding::new("f2", RenameBookmark, ctx),
    ]
}

/// A list's glyph in the tui skin (JetBrains Mono has it).
const LIST_GLYPH: &str = "≡";

/// The tool with no bookmark (estimate: WEEP's words, after the
/// Breakpoints tool's).
fn nothing() -> EmptyState {
    EmptyState {
        icon: "expui/gutter/bookmark",
        glyph: crate::bookmarks::GLYPH,
        title: "Bookmarks",
        description: "Toggle Bookmark in the editor marks the caret's line",
        button: None,
    }
}

pub struct BookmarksTool {
    shell: ToolShell,
    root: PathBuf,
    pub line_source: Option<LineSource>,
    /// Files' lines as last read from disk, with the time they were written.
    disk: HashMap<PathBuf, (Option<SystemTime>, Vec<String>)>,
    folded: HashSet<RowKey>,
    selected: Option<RowKey>,
    /// Where the selection was, for when its row goes.
    selected_ix: usize,
    /// What the field edits.
    renaming: Option<Editing>,
    input: Entity<TextInput>,
    scroll: ScrollHandle,
    tui_scroll: RowScroll,
    reveal: bool,
    _store: Option<Subscription>,
}

impl EventEmitter<BookmarksToolEvent> for BookmarksTool {}

impl Focusable for BookmarksTool {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.shell.focus_handle()
    }
}

impl BookmarksTool {
    pub fn new(root: PathBuf, window: &mut Window, cx: &mut Context<Self>) -> Self {
        bind_keys(cx);
        // Estimate: the field's hint.
        let input = cx.new(|cx| TextInput::new("Description", cx));
        cx.subscribe_in(&input, window, Self::on_input).detach();
        let store = BookmarkStore::try_global(cx).map(|s| cx.observe(&s, |_, _, cx| cx.notify()));
        BookmarksTool {
            shell: ToolShell::new(cx),
            root,
            line_source: None,
            disk: HashMap::new(),
            folded: HashSet::new(),
            selected: None,
            selected_ix: 0,
            renaming: None,
            input,
            scroll: ScrollHandle::new(),
            tui_scroll: RowScroll::default(),
            reveal: false,
            _store: store,
        }
    }

    pub fn shell(&self) -> &ToolShell {
        &self.shell
    }

    /// Line `line` of `path` from its open document, else as it stands on
    /// disk (read again when its modification time moved).
    fn line_text(&mut self, path: &Path, line: usize, cx: &App) -> Option<String> {
        if let Some(text) = self.line_source.as_ref().and_then(|s| s(path, line, cx)) {
            return Some(text);
        }
        let mtime = std::fs::metadata(path).and_then(|m| m.modified()).ok();
        let fresh = self.disk.get(path).is_some_and(|(t, _)| *t == mtime);
        if !fresh {
            let lines = std::fs::read_to_string(path)
                .map(|t| t.lines().map(str::to_string).collect())
                .unwrap_or_default();
            self.disk.insert(path.to_path_buf(), (mtime, lines));
        }
        self.disk.get(path)?.1.get(line).cloned()
    }

    fn rows(&mut self, cx: &App) -> Vec<Row> {
        let Some(store) = BookmarkStore::try_global(cx) else {
            return Vec::new();
        };
        let files = store.read(cx).listed(&self.root);
        let groups = self.groups(cx);
        self.disk.retain(|p, _| files.iter().any(|f| &f.path == p));
        self.folded.retain(|k| match &k.path {
            Some(p) => files.iter().any(|f| &f.path == p),
            None => groups.lists.iter().any(|l| l.id == k.list),
        });
        let folded = self.folded.clone();
        let root = self.root.clone();
        let mut rows = rows(&files, &root, &groups, &folded, |p, l| {
            self.line_text(p, l, cx)
        });
        if self.renaming == Some(Editing::NewList) {
            rows.push(Row::NewList);
        }
        rows
    }

    /// The workspace's lists as the rows group by them.
    fn groups(&self, cx: &App) -> Groups {
        let Some(store) = BookmarkStore::try_global(cx) else {
            return Groups::one();
        };
        let lists = store.read(cx).lists(&self.root);
        Groups {
            lists: lists.all(&self.root),
            default: lists.default_id(),
            shown: lists.shown(),
        }
    }

    /// The selected row's index in `rows`: its key's, else the place it
    /// was at.
    fn selected_index(&mut self, rows: &[Row]) -> Option<usize> {
        if rows.is_empty() {
            return None;
        }
        let ix = self
            .selected
            .as_ref()
            .and_then(|k| rows.iter().position(|r| &r.key() == k))
            .unwrap_or(self.selected_ix.min(rows.len() - 1));
        self.selected_ix = ix;
        self.selected = Some(rows[ix].key());
        Some(ix)
    }

    fn select(&mut self, ix: usize, cx: &mut Context<Self>) {
        let rows = self.rows(cx);
        if let Some(row) = rows.get(ix) {
            self.selected = Some(row.key());
            self.selected_ix = ix;
            self.reveal = true;
            cx.notify();
        }
    }

    fn set_folded(&mut self, fold: bool, cx: &mut Context<Self>) {
        let Some(key) = self.selected.clone() else {
            return;
        };
        // A bookmark's row folds its file.
        let key = RowKey { mark: None, ..key };
        let changed = if fold {
            self.folded.insert(key.clone())
        } else {
            self.folded.remove(&key)
        };
        if changed {
            // The selection goes to the folded row.
            self.selected = Some(key);
            cx.notify();
        }
    }

    fn toggle_fold(&mut self, key: &RowKey, cx: &mut Context<Self>) {
        if !self.folded.remove(key) {
            self.folded.insert(key.clone());
        }
        cx.notify();
    }

    fn confirm(&mut self, cx: &mut Context<Self>) {
        let rows = self.rows(cx);
        let row = self
            .selected_index(&rows)
            .and_then(|ix| rows.get(ix).cloned());
        match row {
            Some(Row::Mark { path, line, .. }) => cx.emit(BookmarksToolEvent::Open { path, line }),
            Some(row @ (Row::File { .. } | Row::List { .. })) => self.toggle_fold(&row.key(), cx),
            Some(Row::NewList) | None => {}
        }
    }

    fn delete(&mut self, _: &DeleteBookmark, _: &mut Window, cx: &mut Context<Self>) {
        match self.selected.clone() {
            Some(RowKey {
                path: Some(path),
                mark: Some(id),
                ..
            }) => remove(&path, id, cx),
            Some(RowKey {
                list, path: None, ..
            }) if self.groups(cx).lists.len() > 1 => {
                cx.emit(BookmarksToolEvent::DeleteList { id: list })
            }
            _ => {}
        }
    }

    fn rename(&mut self, _: &RenameBookmark, window: &mut Window, cx: &mut Context<Self>) {
        match self.selected.clone() {
            Some(key @ RowKey { mark: Some(_), .. }) => self.start_rename(key, window, cx),
            Some(RowKey {
                list, path: None, ..
            }) => self.start_rename_list(list, window, cx),
            _ => {}
        }
    }

    /// The field with `text`, selected, on the row of `editing`.
    fn edit(&mut self, editing: Editing, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.input.update(cx, |i, cx| {
            i.set_text(text, cx);
            i.select_all(cx);
        });
        self.selected = Some(editing.key());
        self.renaming = Some(editing);
        self.reveal = true;
        let handle = self.input.read(cx).focus_handle(cx);
        handle.focus(window, cx);
        cx.notify();
    }

    /// The field over the bookmark's label, holding its description.
    pub fn start_rename(&mut self, key: RowKey, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(store), Some(path), Some(id)) =
            (BookmarkStore::try_global(cx), key.path.clone(), key.mark)
        else {
            return;
        };
        let Some(description) = store.read(cx).description(&path, id) else {
            return;
        };
        let text = description.unwrap_or_default();
        self.edit(Editing::Description(key), &text, window, cx);
    }

    /// The field over a list's name.
    pub fn start_rename_list(&mut self, id: u64, window: &mut Window, cx: &mut Context<Self>) {
        let groups = self.groups(cx);
        if !groups.shown {
            return;
        }
        if let Some(list) = groups.lists.iter().find(|l| l.id == id) {
            let name = list.name.clone();
            self.edit(Editing::ListName(id), &name, window, cx);
        }
    }

    /// `weep/bookmarks/new-list`: a row at the end with the field for the
    /// new list's name (estimate: the IDEs' default name, "New List").
    pub fn start_new_list(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.edit(Editing::NewList, "New List", window, cx);
    }

    fn on_input(
        &mut self,
        input: &Entity<TextInput>,
        event: &InputEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            InputEvent::Submit { .. } => {
                let text = input.read(cx).text().to_string();
                let root = self.root.clone();
                if let (Some(editing), Some(store)) =
                    (self.renaming.take(), BookmarkStore::try_global(cx))
                {
                    match editing {
                        Editing::Description(RowKey {
                            path: Some(path),
                            mark: Some(id),
                            ..
                        }) => store.update(cx, |s, cx| s.set_description(&path, id, &text, cx)),
                        Editing::Description(_) => {}
                        Editing::ListName(id) => {
                            store.update(cx, |s, cx| s.rename_list(&root, id, &text, cx))
                        }
                        Editing::NewList => {
                            let id = store.update(cx, |s, cx| s.create_list(&root, &text, cx));
                            self.selected = Some(RowKey::list(id));
                            self.reveal = true;
                        }
                    }
                }
                self.shell.focus_handle().focus(window, cx);
                cx.notify();
            }
            InputEvent::Cancel => {
                self.renaming = None;
                self.shell.focus_handle().focus(window, cx);
                cx.notify();
            }
            InputEvent::Changed | InputEvent::Tab { .. } => {}
        }
    }

    fn click(&mut self, ix: usize, count: usize, cx: &mut Context<Self>) {
        let rows = self.rows(cx);
        let Some(row) = rows.get(ix).cloned() else {
            return;
        };
        self.select(ix, cx);
        match row {
            Row::Mark { path, line, .. } if count >= 2 => {
                cx.emit(BookmarksToolEvent::Open { path, line })
            }
            row @ (Row::File { .. } | Row::List { .. }) if count >= 2 => {
                self.toggle_fold(&row.key(), cx)
            }
            _ => {}
        }
    }

    /// The row menu (estimate: WEEP's words). On a bookmark: Rename
    /// Bookmark, Move to List (a submenu of the other lists, while lists
    /// show), New List, Delete Bookmark. On a list: Rename List, Set as
    /// Default List, New List, Delete List. On a file: New List.
    fn menu(&mut self, ix: usize, at: Point<Pixels>, cx: &mut Context<Self>) {
        self.select(ix, cx);
        let Some(key) = self.selected.clone() else {
            return;
        };
        let groups = self.groups(cx);
        let entity = cx.entity();
        let item = |label: &str, enabled: bool, f: crate::menu::SelectFn| {
            MenuEntry::Item(MenuItem {
                label: SharedString::from(label.to_string()),
                shortcut: None,
                action: Box::new(PopupCancel),
                enabled,
                on_select: Some(f),
                icon: None,
                extra: Default::default(),
            })
        };
        let new_list = {
            let entity = entity.clone();
            item(
                "New List",
                true,
                Rc::new(move |window, cx| entity.update(cx, |t, cx| t.start_new_list(window, cx))),
            )
        };
        let root = self.root.clone();
        let entries = match (key.path.clone(), key.mark) {
            (Some(path), Some(id)) => {
                let mut entries = vec![{
                    let (entity, key) = (entity.clone(), key.clone());
                    item(
                        "Rename Bookmark",
                        true,
                        Rc::new(move |window, cx| {
                            let key = key.clone();
                            entity.update(cx, |t, cx| t.start_rename(key, window, cx));
                        }),
                    )
                }];
                if groups.shown {
                    let lists = groups
                        .lists
                        .iter()
                        .map(|l| {
                            let (path, to) = (path.clone(), l.id);
                            item(
                                &l.name,
                                l.id != key.list,
                                Rc::new(move |_, cx| {
                                    if let Some(store) = BookmarkStore::try_global(cx) {
                                        store.update(cx, |s, cx| s.move_to_list(&path, id, to, cx));
                                    }
                                }),
                            )
                        })
                        .collect();
                    entries.push(MenuEntry::Submenu {
                        label: "Move to List".into(),
                        entries: lists,
                        filter: None,
                    });
                }
                entries.push(new_list);
                entries.push(item(
                    "Delete Bookmark",
                    true,
                    Rc::new(move |_, cx| remove(&path, id, cx)),
                ));
                entries
            }
            (None, _) if groups.shown => {
                let list = key.list;
                let rename = entity.clone();
                let delete = entity.clone();
                vec![
                    item(
                        "Rename List",
                        true,
                        Rc::new(move |window, cx| {
                            rename.update(cx, |t, cx| t.start_rename_list(list, window, cx))
                        }),
                    ),
                    item(
                        "Set as Default List",
                        groups.default != list,
                        Rc::new(move |_, cx| {
                            if let Some(store) = BookmarkStore::try_global(cx) {
                                store.update(cx, |s, cx| s.set_default_list(&root, list, cx));
                            }
                        }),
                    ),
                    new_list,
                    item(
                        "Delete List",
                        groups.lists.len() > 1,
                        Rc::new(move |_, cx| {
                            delete.update(cx, |_, cx| {
                                cx.emit(BookmarksToolEvent::DeleteList { id: list })
                            })
                        }),
                    ),
                ]
            }
            _ => vec![new_list],
        };
        cx.emit(BookmarksToolEvent::Menu {
            at,
            entries: Rc::new(RefCell::new(entries)),
        });
    }
}

fn remove(path: &Path, id: u64, cx: &mut App) {
    if let Some(store) = BookmarkStore::try_global(cx) {
        store.update(cx, |s, cx| s.remove(path, id, cx));
    }
}

impl crate::list::ListKeys for BookmarksTool {
    fn list_page(&self, _: &Window, cx: &App) -> usize {
        crate::list::scroll_page(&self.scroll, cx)
    }
    fn list_len(&mut self, cx: &mut Context<Self>) -> usize {
        self.rows(cx).len()
    }
    fn list_cursor(&mut self, cx: &mut Context<Self>) -> Option<usize> {
        let rows = self.rows(cx);
        self.selected_index(&rows)
    }
    fn list_set_cursor(&mut self, ix: usize, _: &mut Window, cx: &mut Context<Self>) {
        self.select(ix, cx);
    }
    fn list_focus(&self) -> Option<FocusHandle> {
        Some(self.shell.focus_handle())
    }
    fn list_left(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.set_folded(true, cx);
    }
    fn list_right(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.set_folded(false, cx);
    }
    fn list_confirm(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.confirm(cx);
    }
    fn list_context_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let rows = self.rows(cx);
        if let Some(ix) = self.selected_index(&rows) {
            let at = self.shell.anchor.at(window.mouse_position());
            self.menu(ix, at, cx);
        }
    }
}

impl Render for BookmarksTool {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let root = crate::list::keys(self.shell.list_root("BookmarksTool", cx), cx)
            .on_action(cx.listener(Self::delete))
            .on_action(cx.listener(Self::rename));
        let rows = self.rows(cx);
        if rows.is_empty() {
            self.renaming = None;
            let empty = self.shell.empty(nothing(), cx);
            return root.child(empty);
        }
        // A bookmark gone while renamed ends the rename.
        if let Some(key) = self.renaming.as_ref().map(Editing::key) {
            if !rows.iter().any(|r| r.key() == key) {
                self.renaming = None;
            }
        }
        let selected = self.selected_index(&rows);
        let body = if Skin::current(cx) == Skin::Tui {
            self.render_tui(rows, selected, window, cx)
        } else {
            self.render_fleet(rows, selected, window, cx)
        };
        root.child(body)
    }
}

/// The count's badge, the Search tool's.
fn badge(count: usize, theme: &Theme, m: &Metrics) -> gpui::Div {
    div()
        .h(px(m.search_badge))
        .min_w(px(m.search_badge))
        .px(px(m.search_badge / 4.))
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_center()
        .rounded_full()
        .bg(theme.search_counter_bg)
        .text_color(theme.text_primary)
        .text_size(px(m.search_badge_font))
        .child(SharedString::from(count.to_string()))
}

impl BookmarksTool {
    fn render_fleet(
        &mut self,
        rows: Vec<Row>,
        selected: Option<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = cx.global::<Theme>().clone();
        let m = *cx.global::<Metrics>();
        let focused = self.shell.focus_handle().is_focused(window);
        let entity = cx.entity();
        if self.reveal {
            self.reveal = false;
            if let Some(ix) = selected {
                self.scroll.scroll_to_item(ix);
            }
        }
        let anchor = self.shell.anchor.clone();
        let renaming = self.renaming.as_ref().map(Editing::key);
        // A list's rows lie one step further in: an icon and its gap, so a
        // file's chevron stands under its list's icon.
        let step = |nested: bool| {
            if nested {
                m.icon_size + m.tree_icon_gap
            } else {
                0.
            }
        };
        let children: Vec<AnyElement> = rows
            .into_iter()
            .enumerate()
            .map(|(ix, row)| {
                let is_selected = selected == Some(ix);
                let click = entity.clone();
                let menu = entity.clone();
                let inner = div()
                    .size_full()
                    .flex()
                    .items_center()
                    .rounded(px(m.tree_row_radius))
                    .whitespace_nowrap()
                    .overflow_hidden()
                    .gap(px(m.tree_icon_gap))
                    .pr(px(m.search_badge_right))
                    .when(is_selected && focused, |d| d.bg(theme.list_bg_focused))
                    .when(is_selected && !focused, |d| d.bg(theme.list_bg_selected))
                    .when(!is_selected, |d| d.hover(|s| s.bg(theme.list_bg_hovered)));
                let editing = renaming.as_ref() == Some(&row.key());
                let field = || {
                    div()
                        .flex_1()
                        .min_w_0()
                        .h(px(m.search_result_row - 2. * m.search_result_fill_inset))
                        .child(self.input.clone())
                };
                let chevron = |folded: bool, key: RowKey| {
                    let fold = entity.clone();
                    div()
                        .id(ElementId::NamedInteger(
                            "bookmark-chevron".into(),
                            ix as u64,
                        ))
                        .flex_shrink_0()
                        .on_click(move |_, _, cx| {
                            cx.stop_propagation();
                            fold.update(cx, |t, cx| t.toggle_fold(&key, cx));
                        })
                        .child(icon(
                            if folded {
                                "expui/general/chevronRight"
                            } else {
                                "expui/general/chevronDown"
                            },
                            m.icon_size,
                            theme.icon_secondary,
                        ))
                };
                let inner = match &row {
                    Row::List {
                        name,
                        count,
                        folded,
                        default,
                        ..
                    } => {
                        let inner = inner
                            .pl(px(m.search_result_chevron_x))
                            .child(chevron(*folded, row.key()))
                            .child(icon(
                                "expui/nodes/folder",
                                m.icon_size,
                                theme.icon_secondary,
                            ));
                        if editing {
                            inner.child(field())
                        } else {
                            inner
                                .child(
                                    div()
                                        .min_w_0()
                                        .overflow_hidden()
                                        .text_color(theme.list_text)
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .child(SharedString::from(name.clone())),
                                )
                                .when(*default, |d| {
                                    d.child(
                                        div()
                                            .flex_shrink_0()
                                            .text_color(theme.list_text_secondary)
                                            .child("default"),
                                    )
                                })
                                .child(div().flex_1().min_w_0())
                                .child(badge(*count, &theme, &m))
                        }
                    }
                    Row::NewList => inner
                        .pl(px(m.search_result_chevron_x
                            + m.icon_size
                            + m.tree_icon_gap))
                        .child(icon(
                            "expui/nodes/folder",
                            m.icon_size,
                            theme.icon_secondary,
                        ))
                        .child(field()),
                    Row::File {
                        name,
                        dir,
                        count,
                        folded,
                        nested,
                        ..
                    } => inner
                        .pl(px(m.search_result_chevron_x + step(*nested)))
                        .child(chevron(*folded, row.key()))
                        .child(icon(file_icon(name), m.icon_size, theme.icon_secondary))
                        .child(
                            div()
                                .flex_shrink_0()
                                .text_color(theme.list_text)
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(SharedString::from(name.clone())),
                        )
                        .children(dir.clone().map(|d| {
                            div()
                                .min_w_0()
                                .overflow_hidden()
                                .text_color(theme.list_text_secondary)
                                .child(crate::label::fitted(d))
                        }))
                        .child(div().flex_1().min_w_0())
                        .child(badge(*count, &theme, &m)),
                    Row::Mark {
                        line,
                        text,
                        invalid,
                        mnemonic,
                        nested,
                        ..
                    } => {
                        let (icon_color, text_color) = if *invalid {
                            (theme.icon_secondary, theme.text_tertiary)
                        } else {
                            (theme.icon_yellow, theme.list_text)
                        };
                        let inner = inner.pl(px(m.search_result_line_x + step(*nested))).child(
                            match mnemonic {
                                Some(c) => {
                                    mnemonic_chip(*c, icon_color, &theme, &m).into_any_element()
                                }
                                None => icon("expui/gutter/bookmark", m.icon_size, icon_color)
                                    .into_any_element(),
                            },
                        );
                        if editing {
                            inner
                                .child(
                                    div()
                                        .flex_shrink_0()
                                        .text_color(text_color)
                                        .child(SharedString::from(format!("{}:", line + 1))),
                                )
                                .child(field())
                        } else {
                            inner.child(
                                div()
                                    .min_w_0()
                                    .overflow_hidden()
                                    .text_color(text_color)
                                    .child(SharedString::from(text.clone())),
                            )
                        }
                    }
                };
                div()
                    .id(ElementId::NamedInteger("bookmark-row".into(), ix as u64))
                    .h(px(m.search_result_row))
                    .py(px(m.search_result_fill_inset))
                    .flex_shrink_0()
                    .cursor_pointer()
                    .on_click(move |e, _, cx| {
                        let count = e.click_count();
                        click.update(cx, |t, cx| t.click(ix, count, cx))
                    })
                    .on_mouse_down(MouseButton::Right, move |e, _, cx| {
                        let at = e.position;
                        menu.update(cx, |t, cx| t.menu(ix, at, cx));
                    })
                    .when(selected == Some(ix), |d| d.child(anchor.child()))
                    .child(inner)
                    .into_any_element()
            })
            .collect();
        div()
            .id("bookmarks")
            .size_full()
            .pt(px(m.git_field_top))
            .px(px(m.panel_pad_x))
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .flex()
            .flex_col()
            .map(|d| theme.ui_text(d))
            .children(children)
            .child(crate::scrollbar::top_fade(&self.scroll, &theme, &m))
            .into_any_element()
    }

    fn render_tui(
        &mut self,
        rows: Vec<Row>,
        selected: Option<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = cx.global::<Theme>().clone();
        let cell = Cell::current(cx);
        let (cols, visible) = self.shell.tui_grid();
        let focused = self.shell.focus_handle().is_focused(window);
        let entity = cx.entity();
        let total = rows.len();
        if self.reveal {
            self.reveal = false;
            crate::file_tree::reveal_rows(&mut self.tui_scroll, selected, total, visible);
        }
        self.tui_scroll.top = self.tui_scroll.top.min(total.saturating_sub(visible));
        let top = self.tui_scroll.top;
        let anchor = self.shell.anchor.clone();
        let renaming = self.renaming.as_ref().map(Editing::key);
        let mark = |text: String, color| {
            div()
                .w(px(cell.w))
                .flex_shrink_0()
                .text_color(color)
                .child(SharedString::from(text))
        };
        let children: Vec<AnyElement> = rows
            .into_iter()
            .enumerate()
            .skip(top)
            .take(visible)
            .map(|(ix, row)| {
                let is_selected = selected == Some(ix);
                let click = entity.clone();
                let menu = entity.clone();
                let base = div()
                    .id(ElementId::NamedInteger(
                        "bookmark-row".into(),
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
                        click.update(cx, |t, cx| t.click(ix, count, cx))
                    })
                    .on_mouse_down(MouseButton::Right, move |e, _, cx| {
                        let at = e.position;
                        menu.update(cx, |t, cx| t.menu(ix, at, cx));
                    })
                    .when(is_selected, |d| d.child(anchor.child()));
                let editing = renaming.as_ref() == Some(&row.key());
                let field = || {
                    div()
                        .flex_1()
                        .min_w_0()
                        .h(px(cell.h))
                        .bg(theme.input_bg)
                        .child(self.input.clone())
                };
                let blank = |n: usize| div().w(cell.cols(n)).flex_shrink_0();
                let count_cells = |count: usize| {
                    div()
                        .flex_shrink_0()
                        .text_color(theme.text_tertiary)
                        .child(SharedString::from(count.to_string()))
                };
                match row {
                    // `▾ ≡ name  default  3`.
                    Row::List {
                        name,
                        count,
                        folded,
                        default,
                        ..
                    } => {
                        let base = base
                            .child(mark(
                                if folded { "▸" } else { "▾" }.into(),
                                theme.icon_secondary,
                            ))
                            .child(blank(1))
                            .child(mark(LIST_GLYPH.into(), theme.icon_secondary))
                            .child(blank(1));
                        if editing {
                            base.child(field()).into_any_element()
                        } else {
                            base.child(
                                div()
                                    .min_w_0()
                                    .overflow_hidden()
                                    .text_color(theme.list_text)
                                    .child(SharedString::from(name)),
                            )
                            .when(default, |d| {
                                d.child(
                                    div()
                                        .ml(cell.cols(2))
                                        .flex_shrink_0()
                                        .text_color(theme.text_tertiary)
                                        .child("default"),
                                )
                            })
                            .child(div().flex_1().min_w(px(cell.w)))
                            .child(count_cells(count))
                            .child(blank(1))
                            .into_any_element()
                        }
                    }
                    Row::NewList => base
                        .child(blank(2))
                        .child(mark(LIST_GLYPH.into(), theme.icon_secondary))
                        .child(blank(1))
                        .child(field())
                        .into_any_element(),
                    Row::File {
                        name,
                        dir,
                        count,
                        folded,
                        nested,
                        ..
                    } => {
                        let (glyph, color) = skin::file_glyph(&name, &theme);
                        base.child(blank(if nested { 2 } else { 0 }))
                            .child(mark(
                                if folded { "▸" } else { "▾" }.into(),
                                theme.icon_secondary,
                            ))
                            // `▾ ◆ name`: a blank cell between the chevron and
                            // the file's glyph, as the Symbols tool's rows have.
                            .child(blank(1))
                            .child(mark(glyph.into(), color))
                            .child(blank(1))
                            .child(
                                div()
                                    .min_w_0()
                                    .overflow_hidden()
                                    .text_color(theme.list_text)
                                    .child(SharedString::from(name)),
                            )
                            .children(dir.map(|d| {
                                div()
                                    .ml(cell.cols(2))
                                    .min_w_0()
                                    .overflow_hidden()
                                    .text_color(theme.text_tertiary)
                                    .child(SharedString::from(d))
                            }))
                            .child(div().flex_1().min_w(px(cell.w)))
                            .child(count_cells(count))
                            .child(blank(1))
                            .into_any_element()
                    }
                    Row::Mark {
                        line,
                        text,
                        invalid,
                        mnemonic,
                        nested,
                        ..
                    } => {
                        let (glyph_color, text_color) = if invalid {
                            (theme.text_tertiary, theme.text_tertiary)
                        } else {
                            (theme.icon_yellow, theme.list_text)
                        };
                        let base = base
                            .child(blank(if nested { 4 } else { 2 }))
                            .child(match mnemonic {
                                // The character on a cell of the bookmark's yellow.
                                Some(c) => mark(c.to_string(), theme.background_primary)
                                    .bg(glyph_color)
                                    .flex()
                                    .justify_center(),
                                None => mark(crate::bookmarks::GLYPH.into(), glyph_color),
                            })
                            .child(blank(1));
                        if editing {
                            base.child(
                                div()
                                    .flex_shrink_0()
                                    .text_color(text_color)
                                    .child(SharedString::from(format!("{}: ", line + 1))),
                            )
                            .child(field())
                            .into_any_element()
                        } else {
                            base.child(
                                div()
                                    .min_w_0()
                                    .overflow_hidden()
                                    .text_color(text_color)
                                    .child(SharedString::from(text)),
                            )
                            .into_any_element()
                        }
                    }
                }
            })
            .collect();
        tui_list(
            "bookmarks",
            &entity,
            |this: &mut BookmarksTool| &mut this.tui_scroll,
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
        )
        .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bookmarks::{Bookmark, Invalid};

    #[test]
    fn editing_a_description_keeps_rename_and_delete_off_the_bookmark() {
        let keys = gpui::Keymap::new(bookmark_keys().into());
        let stack = [
            crate::list::context("BookmarksTool"),
            gpui::KeyContext::parse("Input").unwrap(),
        ];
        for key in ["f2", "delete", "backspace"] {
            let typed = [gpui::Keystroke::parse(key).unwrap()];
            assert_eq!(keys.bindings_for_input(&typed, &stack[..1]).0.len(), 1);
            assert!(keys.bindings_for_input(&typed, &stack).0.is_empty());
        }
    }

    fn mark(path: &str, id: u64, line: usize, text: &str, invalid: bool) -> Row {
        Row::Mark {
            list: 0,
            path: PathBuf::from(path),
            id,
            line,
            text: text.into(),
            invalid,
            mnemonic: None,
            nested: false,
        }
    }

    fn bookmark(id: u64, line: usize, description: Option<&str>) -> Bookmark {
        Bookmark {
            id,
            line,
            description: description.map(Into::into),
            mnemonic: None,
            lists: Vec::new(),
        }
    }

    fn files() -> Vec<FileBookmarks> {
        vec![
            FileBookmarks {
                path: PathBuf::from("/w/main.rs"),
                valid: vec![bookmark(1, 0, None), bookmark(2, 4, Some("the loop"))],
                invalid: vec![Invalid {
                    id: 3,
                    line: 2,
                    text: "    gone();".into(),
                    description: None,
                    mnemonic: None,
                    lists: Vec::new(),
                }],
            },
            FileBookmarks {
                path: PathBuf::from("/w/src/lib.rs"),
                valid: vec![bookmark(4, 9, None)],
                invalid: Vec::new(),
            },
        ]
    }

    fn text(_: &Path, line: usize) -> Option<String> {
        match line {
            0 => Some("fn main() {".to_string()),
            4 => Some("    loop {".to_string()),
            _ => None,
        }
    }

    #[test]
    fn rows_read_line_colon_text_grouped_by_file() {
        let root = Path::new("/w");
        let files = files();
        let got = rows(&files, root, &Groups::one(), &HashSet::new(), text);
        assert_eq!(
            got,
            vec![
                Row::File {
                    list: 0,
                    path: PathBuf::from("/w/main.rs"),
                    name: "main.rs".into(),
                    dir: None,
                    count: 3,
                    folded: false,
                    nested: false,
                },
                mark("/w/main.rs", 1, 0, "1: fn main() {", false),
                mark("/w/main.rs", 3, 2, "3: gone();", true),
                mark("/w/main.rs", 2, 4, "5: the loop", false),
                Row::File {
                    list: 0,
                    path: PathBuf::from("/w/src/lib.rs"),
                    name: "lib.rs".into(),
                    dir: Some("src".into()),
                    count: 1,
                    folded: false,
                    nested: false,
                },
                mark("/w/src/lib.rs", 4, 9, "10: ", false),
            ]
        );
        // A folded file shows its row alone.
        let folded = HashSet::from([RowKey::file(0, Path::new("/w/main.rs"))]);
        let got = rows(&files, root, &Groups::one(), &folded, text);
        assert_eq!(got.len(), 3);
        assert!(matches!(&got[0], Row::File { folded: true, .. }));
        assert_eq!(got[1].key(), RowKey::file(0, Path::new("/w/src/lib.rs")));
        assert_eq!(got[2].key().mark, Some(4));
    }

    /// What a row is, in short: its kind, name or text, count or mnemonic.
    fn short(rows: &[Row]) -> Vec<String> {
        rows.iter()
            .map(|r| match r {
                Row::List {
                    name,
                    count,
                    folded,
                    default,
                    ..
                } => format!(
                    "L {name} {count}{}{}",
                    if *default { " default" } else { "" },
                    if *folded { " folded" } else { "" }
                ),
                Row::File {
                    name,
                    count,
                    nested,
                    ..
                } => format!("{}F {name} {count}", if *nested { "  " } else { "" }),
                Row::Mark {
                    text,
                    mnemonic,
                    nested,
                    ..
                } => format!(
                    "{}M {}{text}",
                    if *nested { "    " } else { "  " },
                    mnemonic.map(|c| format!("[{c}] ")).unwrap_or_default()
                ),
                Row::NewList => "new".into(),
            })
            .collect()
    }

    #[test]
    fn a_mnemonic_is_on_its_row_and_no_list_shows_alone() {
        let mut files = files();
        files[0].valid[1].mnemonic = Some('3');
        // A bookmark of a list that is gone lies in the first.
        files[1].valid[0].lists = vec![77];
        let got = rows(
            &files,
            Path::new("/w"),
            &Groups::one(),
            &HashSet::new(),
            text,
        );
        assert_eq!(
            short(&got),
            [
                "F main.rs 3",
                "  M 1: fn main() {",
                "  M 3: gone();",
                "  M [3] 5: the loop",
                "F lib.rs 1",
                "  M 10: ",
            ]
        );
    }

    #[test]
    fn lists_are_groups_with_counts_over_their_files() {
        let mut files = files();
        files[0].valid[1].mnemonic = Some('3');
        // The loop and the invalid one in "Parser"; the rest in the first.
        files[0].valid[1].lists = vec![8];
        files[0].invalid[0].lists = vec![8];
        let groups = Groups {
            lists: vec![
                BookmarkList {
                    id: 5,
                    name: "w".into(),
                },
                BookmarkList {
                    id: 8,
                    name: "Parser".into(),
                },
                BookmarkList {
                    id: 9,
                    name: "Later".into(),
                },
            ],
            default: 8,
            shown: true,
        };
        let root = Path::new("/w");
        let got = rows(&files, root, &groups, &HashSet::new(), text);
        assert_eq!(
            short(&got),
            [
                "L w 2",
                "  F main.rs 1",
                "    M 1: fn main() {",
                "  F lib.rs 1",
                "    M 10: ",
                "L Parser 2 default",
                "  F main.rs 2",
                "    M 3: gone();",
                "    M [3] 5: the loop",
                "L Later 0",
            ]
        );
        // One file under two lists: two rows, each its own key.
        assert_ne!(got[1].key(), got[6].key());
        // A folded list shows its row alone; a file folded under one list
        // stays open under the other.
        let folded = HashSet::from([RowKey::list(5), RowKey::file(5, Path::new("/w/main.rs"))]);
        let got = rows(&files, root, &groups, &folded, text);
        assert_eq!(
            short(&got),
            [
                "L w 2 folded",
                "L Parser 2 default",
                "  F main.rs 2",
                "    M 3: gone();",
                "    M [3] 5: the loop",
                "L Later 0",
            ]
        );
    }
}
