//! M12, the Bookmarks lane: the workspace's side of `bookmarks.rs`.
//!
//! - The Bookmarks tool (`bookmarks_tool.rs`, `weep/bookmarks/jump-to-tool`)
//!   in the left panel, its line texts read from the open documents; its
//!   rows go to their lines here and its menus open here.
//! - `weep/next-bookmark` and `weep/previous-bookmark`: from the active
//!   editor's caret through the file's bookmarks in line order, wrapping
//!   within the file (`bookmarks::step`), as both IDEs go.
//! - The gutter's right-click menu away from a breakpoint: Add or Remove
//!   Bookmark. The tool opens by itself on the workspace's first bookmark.
//! - The leftovers (2026-12-24). `weep/bookmarks/goto-1` … `goto-0`: to
//!   the workspace's bookmark with that digit, in whichever file.
//!   `weep/bookmarks/toggle-with-mnemonic` (and the gutter menu's "Add
//!   Mnemonic Bookmark..."): a chooser in the Goto frame (`list_popup`'s
//!   chooser form), a row per mnemonic with where it is taken; typing the
//!   character or Enter on its row gives it to the line (a taken one
//!   moves, the line's own goes with its bookmark). The IDEs' form is a
//!   grid in a popup, which Fleet has no form for.
//!   `weep/bookmarks/new-list` shows the tool with its field for the
//!   name; a list with bookmarks is deleted after Fleet's confirm dialog.
//! - The workspace's bookmarks are loaded from and kept in `layout.json`
//!   (`bookmarks::persist`).

use super::*;
use crate::bookmarks::{chooser_rows, step, BookmarkStore, BookmarksEvent, MNEMONICS};
use crate::bookmarks_tool::{BookmarksTool, BookmarksToolEvent};
use crate::list_popup::{ListPopup, ListPopupEvent, ListRow};

pub(super) fn actions(d: Div, cx: &Context<Workspace>) -> Div {
    d.on_action(cx.listener(Workspace::bookmarks_jump_to_tool))
        .on_action(cx.listener(Workspace::next_bookmark))
        .on_action(cx.listener(Workspace::previous_bookmark))
        .on_action(cx.listener(Workspace::toggle_bookmark_with_mnemonic))
        .on_action(cx.listener(Workspace::new_bookmark_list))
        .on_action(cx.listener(|this, _: &GotoBookmark1, _, cx| this.go_to_mnemonic('1', cx)))
        .on_action(cx.listener(|this, _: &GotoBookmark2, _, cx| this.go_to_mnemonic('2', cx)))
        .on_action(cx.listener(|this, _: &GotoBookmark3, _, cx| this.go_to_mnemonic('3', cx)))
        .on_action(cx.listener(|this, _: &GotoBookmark4, _, cx| this.go_to_mnemonic('4', cx)))
        .on_action(cx.listener(|this, _: &GotoBookmark5, _, cx| this.go_to_mnemonic('5', cx)))
        .on_action(cx.listener(|this, _: &GotoBookmark6, _, cx| this.go_to_mnemonic('6', cx)))
        .on_action(cx.listener(|this, _: &GotoBookmark7, _, cx| this.go_to_mnemonic('7', cx)))
        .on_action(cx.listener(|this, _: &GotoBookmark8, _, cx| this.go_to_mnemonic('8', cx)))
        .on_action(cx.listener(|this, _: &GotoBookmark9, _, cx| this.go_to_mnemonic('9', cx)))
        .on_action(cx.listener(|this, _: &GotoBookmark0, _, cx| this.go_to_mnemonic('0', cx)))
}

/// The tool, reading a line from its open document when there is one.
pub(super) fn new_tool(
    root: PathBuf,
    window: &mut Window,
    cx: &mut Context<Workspace>,
) -> Entity<BookmarksTool> {
    let tool = cx.new(|cx| BookmarksTool::new(root, window, cx));
    let weak = cx.weak_entity();
    tool.update(cx, |tool, _| {
        tool.line_source = Some(Rc::new(move |path: &Path, line: usize, cx: &App| {
            let this = weak.upgrade()?;
            let doc = this
                .read(cx)
                .documents
                .iter()
                .find(|d| d.read(cx).path.as_deref() == Some(path))?
                .clone();
            let buffer = &doc.read(cx).buffer;
            (line < buffer.line_count()).then(|| buffer.line(line))
        }));
    });
    tool
}

impl Workspace {
    pub(super) fn init_bookmarks(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        crate::bookmarks::persist(self.root.clone(), cx);
        let tool = self.bookmarks.clone();
        cx.subscribe_in(&tool, window, Self::on_bookmarks_event)
            .detach();
        if let Some(store) = BookmarkStore::try_global(cx) {
            // What the layout loaded does not count as a first bookmark.
            self.bookmarks_seen = store.read(cx).any_under(&self.root);
            cx.subscribe_in(&store, window, |this, _, _: &BookmarksEvent, window, cx| {
                this.show_on_first_bookmark(window, cx)
            })
            .detach();
        }
    }

    fn on_bookmarks_event(
        &mut self,
        _: &Entity<BookmarksTool>,
        event: &BookmarksToolEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            BookmarksToolEvent::Open { path, line } => {
                self.go_to_bookmark(path.clone(), *line, cx);
            }
            BookmarksToolEvent::Menu { at, entries } => {
                let entries = std::mem::take(&mut *entries.borrow_mut());
                let focus = window.focused(cx);
                self.open_menu(entries, *at, focus, cx);
            }
            BookmarksToolEvent::DeleteList { id } => self.delete_bookmark_list(*id, cx),
        }
    }

    /// The tool's Delete List: at once for an empty list, after Fleet's
    /// confirm dialog for one with bookmarks, which go with it (words:
    /// WEEP's estimate).
    fn delete_bookmark_list(&mut self, id: u64, cx: &mut Context<Self>) {
        let Some(store) = BookmarkStore::try_global(cx) else {
            return;
        };
        let root = self.root.clone();
        let (count, name) = {
            let store = store.read(cx);
            let name = store
                .lists(&root)
                .all(&root)
                .into_iter()
                .find(|l| l.id == id)
                .map(|l| l.name);
            (store.count_in_list(&root, id), name)
        };
        let Some(name) = name else {
            return;
        };
        if count == 0 {
            store.update(cx, |s, cx| s.delete_list(&root, id, cx));
            return;
        }
        self.confirm(
            format!("Delete the list {name}?"),
            Some(delete_list_words(count).into()),
            vec![
                DialogButton::dangerous("Delete"),
                DialogButton::secondary("Cancel"),
            ],
            cx,
            move |_, choice, cx| {
                if choice == 0 {
                    store.update(cx, |s, cx| s.delete_list(&root, id, cx));
                }
            },
        );
    }

    /// `weep/bookmarks/new-list`: the tool shows, its field for the new
    /// list's name at the end.
    fn new_bookmark_list(
        &mut self,
        _: &NewBookmarkList,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.jump_to_tool(Tool::Bookmarks, window, cx);
        let tool = self.bookmarks.clone();
        tool.update(cx, |t, cx| t.start_new_list(window, cx));
    }

    /// `weep/bookmarks/goto-<n>`: to the workspace's bookmark with that
    /// mnemonic; nothing when none has it.
    fn go_to_mnemonic(&mut self, mnemonic: char, cx: &mut Context<Self>) {
        let Some(store) = BookmarkStore::try_global(cx) else {
            return;
        };
        let place = store.read(cx).find_mnemonic(&self.root, mnemonic);
        if let Some((path, line)) = place {
            self.go_to_bookmark(path, line, cx);
        }
    }

    /// `weep/bookmarks/toggle-with-mnemonic`: the chooser for the active
    /// editor's caret line.
    fn toggle_bookmark_with_mnemonic(
        &mut self,
        _: &ToggleBookmarkWithMnemonic,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(editor) = self.active_editor().cloned() else {
            return;
        };
        let Some(path) = editor.read(cx).document.read(cx).path.clone() else {
            return;
        };
        let line = editor.update(cx, |e, cx| e.cursor_position(cx).row);
        self.choose_mnemonic(path, line, cx);
    }

    /// The mnemonic chooser for `line` of `path`: the Goto-framed list, a
    /// row per mnemonic (the IDEs' order: 1 to 9, 0, A to Z) saying where
    /// it is taken; a typed character or Enter gives it to the line
    /// (`BookmarkStore::toggle_mnemonic`). Words: WEEP's estimates.
    pub(super) fn choose_mnemonic(&mut self, path: PathBuf, line: usize, cx: &mut Context<Self>) {
        let Some(store) = BookmarkStore::try_global(cx) else {
            return;
        };
        let (rows, first) = {
            let store = store.read(cx);
            let taken = store.taken(store.scope_of(&path));
            chooser_rows(&taken, &path, line)
        };
        let list_rows: Vec<ListRow> = rows
            .iter()
            .map(|r| ListRow {
                icon: None,
                text: r.mnemonic.to_string().into(),
                detail: r.place.clone().map(Into::into),
                right: match (r.here, &r.place) {
                    (true, _) => Some("this line".into()),
                    (false, Some(_)) => Some("taken".into()),
                    (false, None) => None,
                },
                dirty: false,
            })
            .collect();
        let popup = cx.new(|cx| {
            ListPopup::new("Bookmark Mnemonic", list_rows, cx)
                .chooser(MNEMONICS.chars().collect(), first)
        });
        cx.subscribe(&popup, move |this, popup, event: &ListPopupEvent, cx| {
            if !this.list_hosted(&popup) {
                return;
            }
            this.unhost_list();
            let rest = this.active_focus_handle(cx);
            this.focus_later(rest, cx);
            if let ListPopupEvent::Open(ix) = event {
                if let Some(row) = rows.get(*ix) {
                    let mnemonic = row.mnemonic;
                    store.update(cx, |s, cx| s.toggle_mnemonic(&path, line, mnemonic, cx));
                }
            }
            cx.notify();
        })
        .detach();
        let handle = popup.read(cx).focus_handle(cx);
        self.host_list(popup);
        self.focus_later(handle, cx);
        cx.notify();
    }

    /// Opens `path` at `line`, the editor taking the focus. Nothing moves
    /// when the file has no editor then: it cannot be read (`open_path`
    /// said so), or it is shown as something else.
    fn go_to_bookmark(&mut self, path: PathBuf, line: usize, cx: &mut Context<Self>) {
        if let Some(handle) = self.open_at(&path, false, cx, |e, cx| e.goto(line, 0, cx)) {
            self.focus_later(handle, cx);
        }
    }

    pub(super) fn edit_path(&mut self, path: &Path, cx: &mut Context<Self>) {
        if let Some(handle) = self.open_at(path, false, cx, |_, _| {}) {
            self.focus_later(handle, cx);
        }
    }

    /// Opens `path` and lets `place` set the caret in the editor that shows
    /// it, whose focus it hands back. `None`, and no caret moved, when the
    /// file has no editor then: it cannot be read, a big one asks first, or
    /// it is shown as something else.
    pub(super) fn open_at(
        &mut self,
        path: &Path,
        preview: bool,
        cx: &mut Context<Self>,
        place: impl FnOnce(&mut EditorView, &mut Context<EditorView>),
    ) -> Option<FocusHandle> {
        self.open_path(path.to_path_buf(), preview, cx);
        let editor = self.editor_showing(path, cx)?;
        editor.update(cx, place);
        Some(editor.read(cx).focus_handle(cx))
    }

    /// The editor `open_path` shows `path` in: a tab dropped on a panel
    /// before one of a split, as it looks for them.
    fn editor_showing(&self, path: &Path, cx: &App) -> Option<Entity<EditorView>> {
        let docked = self.docked.iter().map(|(_, tab)| tab).filter(|tab| {
            tab.path(cx).as_deref() == Some(path) && self.docked_place(tab.id()).is_some()
        });
        let split = self
            .find_tab(path, cx)
            .map(|(p, ix)| &self.panes[p].tabs[ix]);
        docked.chain(split).next()?.editor().cloned()
    }

    /// `weep/bookmarks/jump-to-tool`.
    fn bookmarks_jump_to_tool(
        &mut self,
        _: &BookmarksJumpToTool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.jump_to_tool(Tool::Bookmarks, window, cx);
    }

    fn next_bookmark(&mut self, _: &NextBookmark, _: &mut Window, cx: &mut Context<Self>) {
        self.step_bookmark(false, cx);
    }

    fn previous_bookmark(&mut self, _: &PreviousBookmark, _: &mut Window, cx: &mut Context<Self>) {
        self.step_bookmark(true, cx);
    }

    /// From the active editor's caret to the file's next or previous
    /// bookmark, wrapping within the file (both IDEs, the live pass).
    fn step_bookmark(&mut self, back: bool, cx: &mut Context<Self>) {
        let Some(store) = BookmarkStore::try_global(cx) else {
            return;
        };
        let Some(editor) = self.active_editor().cloned() else {
            return;
        };
        let Some(path) = editor.read(cx).document.read(cx).path.clone() else {
            return;
        };
        let lines: Vec<usize> = store
            .read(cx)
            .in_file(&path)
            .iter()
            .map(|b| b.line)
            .collect();
        let row = editor.update(cx, |e, cx| e.cursor_position(cx).row);
        if let Some(line) = step(&lines, row, back) {
            editor.update(cx, |e, cx| e.goto(line, 0, cx));
        }
    }

    /// M12: a right click in an editor's gutter away from a breakpoint
    /// opens the gutter's menu, where both IDEs add a bookmark (the live
    /// pass): "Add Bookmark", or "Remove Bookmark" on a bookmarked line,
    /// with the toggle's chord (words: WEEP's estimate).
    pub(super) fn gutter_bookmark_menu(
        &mut self,
        editor: &Entity<EditorView>,
        position: Point<Pixels>,
        path: &Path,
        line: usize,
        cx: &mut Context<Self>,
    ) {
        let Some(store) = BookmarkStore::try_global(cx) else {
            return;
        };
        let has = store.read(cx).at(path, line).is_some();
        let path = path.to_path_buf();
        let chooser = {
            let (this, path) = (cx.weak_entity(), path.clone());
            crate::menu::MenuEntry::Item(crate::menu::MenuItem {
                label: "Add Mnemonic Bookmark...".into(),
                shortcut: crate::keymap::hint_for(cx, "weep/bookmarks/toggle-with-mnemonic")
                    .map(Into::into),
                action: Box::new(PopupCancel),
                enabled: true,
                on_select: Some(Rc::new(move |_, cx| {
                    let path = path.clone();
                    if let Some(this) = this.upgrade() {
                        this.update(cx, |this, cx| this.choose_mnemonic(path, line, cx));
                    }
                })),
                icon: None,
                extra: Default::default(),
            })
        };
        let mut entries = vec![crate::menu::MenuEntry::Item(crate::menu::MenuItem {
            label: if has {
                "Remove Bookmark"
            } else {
                "Add Bookmark"
            }
            .into(),
            shortcut: crate::keymap::hint_for(cx, "weep/toggle-bookmark").map(Into::into),
            action: Box::new(PopupCancel),
            enabled: true,
            on_select: Some(Rc::new(move |_, cx| {
                if let Some(store) = BookmarkStore::try_global(cx) {
                    store.update(cx, |s, cx| s.toggle(&path, &[line], cx));
                }
            })),
            icon: None,
            extra: Default::default(),
        })];
        entries.push(chooser);
        let focus = editor.read(cx).focus_handle(cx);
        self.open_menu(entries, position, Some(focus), cx);
    }

    /// Both IDEs open their tool by itself on the first bookmark (the live
    /// pass): when the workspace goes from none to one, the tool shows,
    /// the focus staying where it was.
    fn show_on_first_bookmark(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(store) = BookmarkStore::try_global(cx) else {
            return;
        };
        let any = store.read(cx).any_under(&self.root);
        let first = any && !self.bookmarks_seen;
        self.bookmarks_seen = any;
        if first && self.side_showing(Tool::Bookmarks).is_none() {
            let focused = window.focused(cx);
            self.jump_to_tool(Tool::Bookmarks, window, cx);
            if let Some(handle) = focused {
                handle.focus(window, cx);
            }
        }
    }
}

/// The confirm dialog's second line for a list with `count` bookmarks.
fn delete_list_words(count: usize) -> String {
    if count == 1 {
        "Its bookmark is deleted with it.".to_string()
    } else {
        format!("Its {count} bookmarks are deleted with it.")
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_question_counts_the_bookmarks() {
        assert_eq!(
            super::delete_list_words(1),
            "Its bookmark is deleted with it."
        );
        assert_eq!(
            super::delete_list_words(3),
            "Its 3 bookmarks are deleted with it."
        );
    }
}
