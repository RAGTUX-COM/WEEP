//! M12: a file's bookmarks in its editor (`bookmarks.rs` holds them).
//!
//! - `weep/toggle-bookmark` adds or removes one on every caret's line.
//! - The gutter mark: expui's `gutter/bookmark` (Apache-2.0) in
//!   `icon.background.yellow`, in its 16 px box in the fold chevron's
//!   column, the one place no other mark uses, so breakpoints, run icons,
//!   the M9 marks and git's line status all keep theirs. Where a chevron
//!   shows on the row (a folded head, or a foldable row while the pointer
//!   is over the gutter) the bookmark moves to the breakpoint's spot in
//!   the number's place, as a run icon does, when nothing else is there,
//!   and is hidden otherwise ([`spot`]). The tui skin: `■` in the fold cell,
//!   else the first cell. Estimates all: Fleet has no bookmarks.
//! - A bookmark with a mnemonic (2026-12-24) shows it in the same place:
//!   WEEP's chip, the character in the background's colour on a rounded
//!   square of the bookmark's yellow (`bookmarks_tool::mnemonic_chip`); in
//!   the tui skin the character on a yellow cell.
//!   `weep/bookmarks/toggle-1` … `toggle-0` give the primary caret's line
//!   that digit (`BookmarkStore::toggle_mnemonic`).
//! - A click on the mark in the fold column removes it, as a click on a
//!   breakpoint does; the pointer over it shows its description.

use super::{EditorView, FoldQuery};
use crate::actions::*;
use crate::bookmarks::BookmarkStore;
use crate::tooltip::Tooltip;
use gpui::{div, prelude::*, px, AnyElement, App, Context, Window};

/// The expui icon (`assets/icons/expui/gutter/bookmark.svg`).
pub(super) const ICON: &str = "icons/expui/gutter/bookmark.svg";
/// The tui skin's glyph.
pub(super) const GLYPH: &str = crate::bookmarks::GLYPH;

/// Where a row's bookmark is drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Spot {
    /// The fold chevron's column (the tui fold cell).
    Fold,
    /// The breakpoint's and run icon's spot, over the number (the tui
    /// first cell).
    Icon,
}

/// The bookmark's place on a row: the fold column unless something shows
/// there (a chevron, a run icon put after the numbers), else the icon spot
/// unless a breakpoint, a run icon, a gutter mark or the breakpoint hint is
/// there; `None` when both are taken.
pub(super) fn spot(fold_taken: bool, icon_taken: bool) -> Option<Spot> {
    if !fold_taken {
        Some(Spot::Fold)
    } else if !icon_taken {
        Some(Spot::Icon)
    } else {
        None
    }
}

impl EditorView {
    /// The file's bookmarked rows, in order (none in a hosted view or a
    /// document without a path).
    pub(super) fn bookmark_rows(&self, cx: &App) -> Vec<usize> {
        if !self.options.bookmarks {
            return Vec::new();
        }
        let Some(path) = self.document.read(cx).path.as_deref() else {
            return Vec::new();
        };
        let Some(store) = BookmarkStore::try_global(cx) else {
            return Vec::new();
        };
        store
            .read(cx)
            .in_file(path)
            .iter()
            .map(|b| b.line)
            .collect()
    }

    /// The file's bookmarked rows with their mnemonics, in row order.
    pub(super) fn bookmark_marks(&self, cx: &App) -> Vec<(usize, Option<char>)> {
        if !self.options.bookmarks {
            return Vec::new();
        }
        let Some(path) = self.document.read(cx).path.as_deref() else {
            return Vec::new();
        };
        let Some(store) = BookmarkStore::try_global(cx) else {
            return Vec::new();
        };
        store
            .read(cx)
            .in_file(path)
            .iter()
            .map(|b| (b.line, b.mnemonic))
            .collect()
    }

    /// `weep/bookmarks/toggle-<n>`: the mnemonic on the primary caret's
    /// line (one line: a mnemonic is on one bookmark).
    pub(super) fn toggle_bookmark_mnemonic(&mut self, mnemonic: char, cx: &mut Context<Self>) {
        if !self.options.bookmarks {
            return;
        }
        let Some(path) = self.document.read(cx).path.clone() else {
            return;
        };
        let row = self.cursor_position(cx).row;
        if let Some(store) = BookmarkStore::try_global(cx) {
            store.update(cx, |s, cx| s.toggle_mnemonic(&path, row, mnemonic, cx));
        }
    }

    /// The ten digits' actions on `d` (the editor's root).
    pub(super) fn bookmark_mnemonic_actions<E: InteractiveElement>(d: E, cx: &Context<Self>) -> E {
        macro_rules! digits {
            ($d:expr, $($action:ident => $c:literal),*) => {
                $d $(.on_action(cx.listener(|this, _: &$action, _, cx| {
                    this.toggle_bookmark_mnemonic($c, cx)
                })))*
            };
        }
        digits!(d,
            ToggleBookmark1 => '1', ToggleBookmark2 => '2', ToggleBookmark3 => '3',
            ToggleBookmark4 => '4', ToggleBookmark5 => '5', ToggleBookmark6 => '6',
            ToggleBookmark7 => '7', ToggleBookmark8 => '8', ToggleBookmark9 => '9',
            ToggleBookmark0 => '0')
    }

    /// Repaints when the store changes.
    pub(super) fn watch_bookmarks(&mut self, cx: &mut Context<Self>) {
        if let Some(store) = BookmarkStore::try_global(cx) {
            cx.observe(&store, |_, _, cx| cx.notify()).detach();
        }
    }

    /// `weep/toggle-bookmark`: on every caret's line.
    pub(super) fn toggle_bookmark(
        &mut self,
        _: &ToggleBookmark,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let rows = self.caret_rows(cx);
        self.toggle_bookmarks(&rows, cx);
    }

    /// Adds a bookmark on each row without one, removes each one there.
    pub(super) fn toggle_bookmarks(&mut self, rows: &[usize], cx: &mut Context<Self>) {
        if !self.options.bookmarks {
            return;
        }
        let Some(path) = self.document.read(cx).path.clone() else {
            return;
        };
        if let Some(store) = BookmarkStore::try_global(cx) {
            store.update(cx, |s, cx| s.toggle(&path, rows, cx));
        }
    }

    /// Whether the fold column of `row` shows the bookmark (no chevron
    /// there): the click's test.
    pub(super) fn bookmark_in_fold_column(&mut self, row: usize, cx: &App) -> bool {
        let chevron = self.options.foldings
            && (self.map.fold_at_head(row).is_some() || self.document.update_folds(cx, row));
        let run_after = self.options.run_after_numbers
            && self.options.run_in_gutter
            && self.run_rows(cx).iter().any(|(r, _)| *r == row);
        !chevron && !run_after && self.bookmark_rows(cx).contains(&row)
    }

    /// A hover spot over each bookmark in the fold column, saying its
    /// description ("Bookmark" without one).
    pub(super) fn render_bookmark_tips(&mut self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let rows = self.bookmark_rows(cx);
        if rows.is_empty() {
            return Vec::new();
        }
        let Some(path) = self.document.read(cx).path.clone() else {
            return Vec::new();
        };
        let Some(store) = BookmarkStore::try_global(cx) else {
            return Vec::new();
        };
        let list = store.read(cx).in_file(&path).to_vec();
        let lh = self.line_height();
        let height = self.last_bounds.size.height;
        let sticky = lh * self.sticky_rows.len() as f32;
        let x = self.text_offset() + px(self.tm.fold_chevron_x);
        let width = px(self.tm.icon_size);
        let list: Vec<_> = list
            .into_iter()
            .filter(|b| self.bookmark_in_fold_column(b.line, cx))
            .collect();
        list.into_iter()
            .filter(|b| {
                self.map
                    .rows
                    .get(b.line)
                    .is_some_and(|r| !r.segments.is_empty())
            })
            .filter_map(|b| {
                let y = self.map.top(self.map.display_row(b.line, 0)) - self.scroll_y;
                if y < sticky || y + lh > height {
                    return None;
                }
                let words = tip_words(b.description.as_deref(), b.mnemonic);
                Some(
                    div()
                        .id(("bookmark-tip", b.line))
                        .absolute()
                        .left(x)
                        .top(y)
                        .w(width)
                        .h(lh)
                        .tooltip(Tooltip::text(words))
                        .into_any_element(),
                )
            })
            .collect()
    }
}

/// What the pointer over a mark says: the description, "Bookmark" without
/// one, the mnemonic before either (estimate: WEEP's words).
pub(super) fn tip_words(description: Option<&str>, mnemonic: Option<char>) -> String {
    let words = description.unwrap_or("Bookmark");
    match mnemonic {
        Some(m) => format!("{m}: {words}"),
        None => words.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tip_says_the_mnemonic_first() {
        assert_eq!(tip_words(None, None), "Bookmark");
        assert_eq!(tip_words(Some("the loop"), None), "the loop");
        assert_eq!(tip_words(None, Some('3')), "3: Bookmark");
        assert_eq!(tip_words(Some("the loop"), Some('K')), "K: the loop");
    }

    #[test]
    fn the_fold_column_first_then_the_icon_spot() {
        assert_eq!(spot(false, false), Some(Spot::Fold));
        assert_eq!(spot(false, true), Some(Spot::Fold));
        assert_eq!(spot(true, false), Some(Spot::Icon));
        assert_eq!(spot(true, true), None);
    }
}
