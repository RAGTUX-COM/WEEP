//! Unloaded documents show file actions. A locked document keeps its
//! text, with a hint next to the caret on edit.

use super::*;
use gpui::AnyElement;

impl EditorView {
    pub(crate) fn can_edit(&self, cx: &App) -> bool {
        let doc = self.document.read(cx);
        !self.read_only && !doc.is_read_only() && doc.too_big().is_none()
    }

    /// Whether the document refuses edits: a read-only file (the card comes
    /// up) or one too big to have been read.
    pub(super) fn refuse_edit(&mut self, cx: &mut Context<Self>) -> bool {
        let doc = self.document.read(cx);
        if doc.too_big().is_some() {
            return true;
        }
        if !doc.is_read_only() {
            return false;
        }
        let head = self.with_buffer(cx, |c, _| c.selection.head);
        self.read_only_hint = Some(head);
        cx.notify();
        true
    }

    /// The card, while it is up: its top on the caret line's bottom, its
    /// left edge at the text column's start.
    pub(super) fn render_read_only_hint(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let shown_at = self.read_only_hint?;
        let head = self.with_buffer(cx, |c, _| c.selection.head);
        if head != shown_at || !self.document.read(cx).is_read_only() {
            self.read_only_hint = None;
            return None;
        }
        let mut anchor = self.char_bounds(head, true, window, cx);
        anchor.origin.x = self.text_offset() + px(self.tm.gutter_width) - self.scroll_x;
        let theme = cx.global::<Theme>();
        let m = *cx.global::<Metrics>();
        Some(if Skin::current(cx) == Skin::Tui {
            let at = point(anchor.left().max(px(0.)), anchor.bottom());
            crate::file_states::read_only_card_tui(at, theme, m, Cell::current(cx))
        } else {
            crate::file_states::read_only_card(self.last_bounds.size, anchor, theme, &m, window)
        })
    }
}
