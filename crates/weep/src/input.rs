//! A text field, single-line unless its owner opts into wrapping and
//! paragraphs. It owns the text, a selection and
//! the platform's text input (IME, dead keys); the container paints the frame
//! (`inputField.border.*`, the focus ring) around it, since in the find bar
//! the frame spans the buttons too.

mod multiline;

use crate::skin::{Cell, Skin};
use crate::theme::{Metrics, Theme};
use gpui::{
    actions, div, fill, point, prelude::*, px, size, App, Bounds, ClipboardItem, ContentMask,
    Context, CursorStyle, Element, ElementId, ElementInputHandler, Entity, EntityInputHandler,
    EventEmitter, FocusHandle, Focusable, GlobalElementId, Hitbox, HitboxBehavior,
    InspectorElementId, KeyBinding, LayoutId, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, Pixels, Point, ShapedLine, SharedString, Style, TextAlign, TextRun,
    UTF16Selection, Window,
};
use std::{borrow::Cow, ops::Range};
use weep_settings::CaretShape;

actions!(
    input,
    [
        InputLeft,
        InputRight,
        InputSelectLeft,
        InputSelectRight,
        InputWordLeft,
        InputWordRight,
        InputSelectWordLeft,
        InputSelectWordRight,
        InputHome,
        InputEnd,
        InputSelectHome,
        InputSelectEnd,
        InputBackspace,
        InputDelete,
        InputDeleteWordBackward,
        InputSelectAll,
        InputCopy,
        InputCut,
        InputPaste,
        InputSubmit,
        InputSubmitBack,
        InputLineBreak,
        InputCancel,
        InputTab,
        InputBackTab,
    ]
);

/// What the field tells its owner.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InputEvent {
    Changed,
    /// Ctrl+Enter (Command+Enter on macOS), also Enter or Shift+Enter on one line.
    Submit {
        shift: bool,
    },
    Cancel,
    /// Tab (`shift` for Shift+Tab): the owner moves the focus.
    Tab {
        shift: bool,
    },
}

fn submit_keys() -> [KeyBinding; 5] {
    let single = Some("Input && !Multiline");
    let multi = Some("Multiline");
    let chord = if cfg!(target_os = "macos") {
        "cmd-enter"
    } else {
        "ctrl-enter"
    };
    [
        KeyBinding::new("enter", InputSubmit, single),
        KeyBinding::new("shift-enter", InputSubmitBack, single),
        KeyBinding::new("enter", InputLineBreak, multi),
        KeyBinding::new("shift-enter", InputLineBreak, multi),
        KeyBinding::new(chord, InputSubmit, Some("Input && !TextSearchPopup")),
    ]
}

fn field_keys() -> impl IntoIterator<Item = KeyBinding> {
    let ctx = Some("Input");
    let single = Some("Input && !Multiline");
    [
        KeyBinding::new("left", InputLeft, ctx),
        KeyBinding::new("right", InputRight, ctx),
        KeyBinding::new("shift-left", InputSelectLeft, ctx),
        KeyBinding::new("shift-right", InputSelectRight, ctx),
        KeyBinding::new("home", InputHome, single),
        KeyBinding::new("end", InputEnd, single),
        KeyBinding::new("shift-home", InputSelectHome, single),
        KeyBinding::new("shift-end", InputSelectEnd, single),
        KeyBinding::new("backspace", InputBackspace, ctx),
        KeyBinding::new("shift-backspace", InputBackspace, ctx),
        KeyBinding::new("delete", InputDelete, ctx),
        KeyBinding::new("ctrl-insert", InputCopy, ctx),
        KeyBinding::new("shift-insert", InputPaste, ctx),
        #[cfg(not(target_os = "macos"))]
        KeyBinding::new(
            "shift-delete",
            InputCut,
            Some("Input && (!RunPopup || InputSelection)"),
        ),
        KeyBinding::new("escape", InputCancel, ctx),
        KeyBinding::new("tab", InputTab, ctx),
        KeyBinding::new("shift-tab", InputBackTab, ctx),
    ]
}

pub fn bind_keys(cx: &mut App) {
    let ctx = Some("Input");
    let single = Some("Input && !Multiline");
    cx.bind_keys(submit_keys());
    multiline::bind_keys(cx);
    cx.bind_keys(field_keys());
    // The platform's own text-field chords: Option moves by words and Command
    // to the line's ends and the clipboard on macOS, Ctrl elsewhere.
    if cfg!(target_os = "macos") {
        cx.bind_keys([
            KeyBinding::new("alt-left", InputWordLeft, ctx),
            KeyBinding::new("alt-right", InputWordRight, ctx),
            KeyBinding::new("alt-shift-left", InputSelectWordLeft, ctx),
            KeyBinding::new("alt-shift-right", InputSelectWordRight, ctx),
            KeyBinding::new("cmd-left", InputHome, single),
            KeyBinding::new("cmd-right", InputEnd, single),
            KeyBinding::new("cmd-shift-left", InputSelectHome, single),
            KeyBinding::new("cmd-shift-right", InputSelectEnd, single),
            KeyBinding::new("alt-backspace", InputDeleteWordBackward, ctx),
            KeyBinding::new("cmd-a", InputSelectAll, ctx),
            KeyBinding::new("cmd-c", InputCopy, ctx),
            KeyBinding::new("cmd-x", InputCut, ctx),
            KeyBinding::new("cmd-v", InputPaste, ctx),
        ]);
    } else {
        cx.bind_keys([
            KeyBinding::new("ctrl-left", InputWordLeft, ctx),
            KeyBinding::new("ctrl-right", InputWordRight, ctx),
            KeyBinding::new("ctrl-shift-left", InputSelectWordLeft, ctx),
            KeyBinding::new("ctrl-shift-right", InputSelectWordRight, ctx),
            KeyBinding::new("ctrl-backspace", InputDeleteWordBackward, ctx),
            KeyBinding::new("ctrl-a", InputSelectAll, ctx),
            KeyBinding::new("ctrl-c", InputCopy, ctx),
            KeyBinding::new("ctrl-x", InputCut, ctx),
            KeyBinding::new("ctrl-v", InputPaste, ctx),
        ]);
    }
}

/// At a soft wrap the same byte ends one row and starts the next.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum WrapSide {
    PreviousRow,
    #[default]
    NextRow,
}

pub struct TextInput {
    focus_handle: FocusHandle,
    content: String,
    placeholder: SharedString,
    short_hints: Vec<SharedString>,
    /// Byte offsets into `content`.
    selected_range: Range<usize>,
    selection_reversed: bool,
    marked_range: Option<Range<usize>>,
    last_layout: Option<ShapedLine>,
    last_bounds: Option<Bounds<Pixels>>,
    /// How far the text is shifted left to keep the caret in the field
    /// (a path longer than the prompt's field shows its end, as Fleet's).
    scroll_x: f32,
    multiline: Option<Box<multiline::Multiline>>,
    is_selecting: bool,
    /// Paint with the editor's monospace face (the search tool's fields) or the UI face.
    pub mono: bool,
    /// The tui skin: keep the cell before the text for the `›` shown while
    /// focused (true by default; a field with its own prompt turns it off).
    pub tui_prompt: bool,
    /// The tui skin: a blank cell after the prompt's, as the prompts of
    /// the popups have (`› query`).
    pub tui_blank: bool,
    /// A password's field: every char is painted as `•` and nothing is
    /// copied or cut out of it (the Database tool's password dialog).
    pub masked: bool,
    /// Tab and Shift+Tab go on to the field's component as `focus-next`
    /// and `focus-prev` (`focus_cycle.rs`) instead of [`InputEvent::Tab`].
    pub pass_tab: bool,
    /// Vim mode's normal mode in the field (`weep.vim.fields`), after an
    /// Escape; None while it types (`crate::vim::FieldVim`).
    vim: Option<crate::vim::FieldVim>,
    /// The text's colour in place of the theme's (the Keymap table's When
    /// field paints an expression that does not parse in the danger colour).
    color: Option<gpui::Hsla>,
}

/// What a masked field paints for each char.
const MASK: char = '•';

/// The byte offset in a masked field's painted text of the byte offset
/// `offset` in `content`.
pub fn masked_offset(content: &str, offset: usize) -> usize {
    content[..offset.min(content.len())].chars().count() * MASK.len_utf8()
}

/// The byte offset in `content` of the byte offset `shown` in its masked
/// painting.
pub fn unmasked_offset(content: &str, shown: usize) -> usize {
    content
        .char_indices()
        .nth(shown / MASK.len_utf8())
        .map_or(content.len(), |(at, _)| at)
}

impl EventEmitter<InputEvent> for TextInput {}

impl Focusable for TextInput {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// The message's row pitch scales with the UI font (18 px at 110%).
pub fn multiline_line_height(m: &Metrics) -> f32 {
    (m.ui_font_size * 16. / 13.).round().max(1.)
}

fn field_text(text: &str, multiline: bool) -> Cow<'_, str> {
    if !text.contains('\r') && (multiline || !text.contains('\n')) {
        return Cow::Borrowed(text);
    }
    let separator = if multiline { "\n" } else { " " };
    Cow::Owned(
        text.replace("\r\n", separator)
            .replace(['\r', '\n'], separator),
    )
}

fn replace_content(
    content: &mut String,
    range: Range<usize>,
    text: &str,
    multiline: bool,
) -> Range<usize> {
    let inserted = field_text(text, multiline);
    let at = range.start;
    content.replace_range(range, &inserted);
    at..at + inserted.len()
}

fn utf16_offset(text: &str, offset: usize) -> usize {
    let mut bytes = 0;
    let mut units = 0;
    for ch in text.chars() {
        if units >= offset {
            break;
        }
        units += ch.len_utf16();
        bytes += ch.len_utf8();
    }
    bytes
}

// The IME describes its selection in the original UTF-16 text. Each CRLF
// becomes one byte in either kind of field, before the next character.
fn marked_offset(text: &str, units: usize) -> usize {
    let prefix = &text[..utf16_offset(text, units)];
    prefix.len() - prefix.matches("\r\n").count()
}

impl TextInput {
    pub fn new(placeholder: impl Into<SharedString>, cx: &mut Context<Self>) -> Self {
        TextInput {
            focus_handle: cx.focus_handle(),
            content: String::new(),
            placeholder: placeholder.into(),
            short_hints: Vec::new(),
            selected_range: 0..0,
            selection_reversed: false,
            marked_range: None,
            last_layout: None,
            last_bounds: None,
            scroll_x: 0.,
            multiline: None,
            is_selecting: false,
            mono: false,
            tui_prompt: true,
            tui_blank: false,
            masked: false,
            pass_tab: false,
            vim: None,
            color: None,
        }
    }

    fn content_changed(&mut self) {
        self.last_layout = None;
        if let Some(state) = self.multiline.as_mut() {
            state.invalidate(&self.content);
        }
    }

    /// The cells before the text in the tui skin: the prompt's, and the
    /// blank one after it.
    fn tui_lead(&self) -> usize {
        match (self.tui_prompt, self.tui_blank) {
            (false, _) => 0,
            (true, false) => 1,
            (true, true) => 2,
        }
    }

    /// An offset in `content` as one in the painted text.
    fn shown(&self, offset: usize) -> usize {
        if self.masked {
            masked_offset(&self.content, offset)
        } else {
            offset
        }
    }

    /// An offset in the painted text as one in `content`.
    fn unshown(&self, offset: usize) -> usize {
        if self.masked {
            unmasked_offset(&self.content, offset)
        } else {
            offset
        }
    }

    pub fn text(&self) -> &str {
        &self.content
    }

    pub fn is_empty(&self) -> bool {
        self.content.is_empty()
    }

    /// Whether some text is selected (a console's Ctrl+C copies it, else
    /// interrupts).
    pub fn has_selection(&self) -> bool {
        !self.selected_range.is_empty()
    }

    /// Nothing selected and nothing after the caret: Delete would do
    /// nothing here (M12: the Recent Locations list takes it then).
    pub fn caret_at_end(&self) -> bool {
        self.selected_range.is_empty() && self.cursor_offset() == self.content.len()
    }

    /// Replaces the text and selects all of it (what Fleet's find field does
    /// with the selection it opens on), without an event.
    pub fn set_text(&mut self, text: &str, cx: &mut Context<Self>) {
        self.vim = None;
        self.content = field_text(text, self.is_multiline()).into_owned();
        self.content_changed();
        self.selected_range = 0..self.content.len();
        self.selection_reversed = false;
        self.marked_range = None;
        cx.notify();
    }

    /// Replaces the text with the caret at its end and nothing selected.
    pub fn set_text_at_end(&mut self, text: &str, cx: &mut Context<Self>) {
        self.content = field_text(text, self.is_multiline()).into_owned();
        self.content_changed();
        self.selected_range = self.content.len()..self.content.len();
        self.selection_reversed = false;
        self.marked_range = None;
        cx.notify();
    }

    pub fn short_hints(mut self, hints: impl IntoIterator<Item = SharedString>) -> Self {
        self.short_hints = hints.into_iter().collect();
        self
    }

    pub fn set_placeholder(
        &mut self,
        placeholder: impl Into<SharedString>,
        cx: &mut Context<Self>,
    ) {
        self.placeholder = placeholder.into();
        self.short_hints.clear();
        cx.notify();
    }

    /// Selects a byte range of the text (the tree's rename selects the stem).
    pub fn select_range(&mut self, range: std::ops::Range<usize>, cx: &mut Context<Self>) {
        let start = self.content.floor_char_boundary(range.start);
        self.selected_range = start..self.content.floor_char_boundary(range.end.max(start));
        self.selection_reversed = false;
        self.reset_motion();
        cx.notify();
    }

    pub fn select_all(&mut self, cx: &mut Context<Self>) {
        self.select_range(0..self.content.len(), cx);
    }

    /// The text painted in `color`, or the theme's input text for none.
    pub fn set_color(&mut self, color: Option<gpui::Hsla>, cx: &mut Context<Self>) {
        if self.color != color {
            self.color = color;
            cx.notify();
        }
    }

    pub fn is_focused(&self, window: &Window) -> bool {
        self.focus_handle.is_focused(window)
    }

    fn cursor_offset(&self) -> usize {
        if self.selection_reversed {
            self.selected_range.start
        } else {
            self.selected_range.end
        }
    }

    fn move_to(&mut self, offset: usize, cx: &mut Context<Self>) {
        self.reset_motion();
        self.selected_range = offset..offset;
        self.selection_reversed = false;
        cx.notify();
    }

    fn select_to(&mut self, offset: usize, cx: &mut Context<Self>) {
        self.reset_motion();
        if self.selection_reversed {
            self.selected_range.start = offset;
        } else {
            self.selected_range.end = offset;
        }
        if self.selected_range.end < self.selected_range.start {
            self.selection_reversed = !self.selection_reversed;
            self.selected_range = self.selected_range.end..self.selected_range.start;
        }
        cx.notify();
    }

    fn previous_boundary(&self, offset: usize) -> usize {
        self.content[..offset]
            .char_indices()
            .next_back()
            .map(|(i, _)| i)
            .unwrap_or(0)
    }

    fn next_boundary(&self, offset: usize) -> usize {
        self.content[offset..]
            .chars()
            .next()
            .map(|c| offset + c.len_utf8())
            .unwrap_or(self.content.len())
    }

    fn word_left(&self, offset: usize) -> usize {
        let mut i = offset;
        let chars: Vec<(usize, char)> = self.content[..offset].char_indices().collect();
        let mut k = chars.len();
        while k > 0 && chars[k - 1].1.is_whitespace() {
            k -= 1;
            i = chars[k].0;
        }
        if k == 0 {
            return 0;
        }
        let kind = is_word(chars[k - 1].1);
        while k > 0 && !chars[k - 1].1.is_whitespace() && is_word(chars[k - 1].1) == kind {
            k -= 1;
            i = chars[k].0;
        }
        i
    }

    fn word_right(&self, offset: usize) -> usize {
        let mut i = offset;
        let rest: Vec<char> = self.content[offset..].chars().collect();
        let mut k = 0;
        if k < rest.len() && !rest[k].is_whitespace() {
            let kind = is_word(rest[k]);
            while k < rest.len() && !rest[k].is_whitespace() && is_word(rest[k]) == kind {
                i += rest[k].len_utf8();
                k += 1;
            }
        }
        while k < rest.len() && rest[k].is_whitespace() {
            i += rest[k].len_utf8();
            k += 1;
        }
        i
    }

    fn offset_from_utf16(&self, offset: usize) -> usize {
        utf16_offset(&self.content, offset)
    }

    fn offset_to_utf16(&self, offset: usize) -> usize {
        let mut utf16 = 0;
        let mut utf8 = 0;
        for ch in self.content.chars() {
            if utf8 >= offset {
                break;
            }
            utf8 += ch.len_utf8();
            utf16 += ch.len_utf16();
        }
        utf16
    }

    fn range_to_utf16(&self, range: &Range<usize>) -> Range<usize> {
        self.offset_to_utf16(range.start)..self.offset_to_utf16(range.end)
    }

    fn range_from_utf16(&self, range: &Range<usize>) -> Range<usize> {
        self.offset_from_utf16(range.start)..self.offset_from_utf16(range.end)
    }

    fn index_for_mouse_position(&self, position: Point<Pixels>) -> (usize, WrapSide) {
        if self.content.is_empty() {
            return (0, WrapSide::NextRow);
        }
        if let Some(state) = self.multiline.as_deref().filter(|_| !self.masked) {
            return state
                .hit(position)
                .unwrap_or((self.cursor_offset(), WrapSide::NextRow));
        }
        let (Some(bounds), Some(line)) = (self.last_bounds.as_ref(), self.last_layout.as_ref())
        else {
            return (0, WrapSide::NextRow);
        };
        (
            self.unshown(crate::text_rows::closest_byte(
                line,
                position.x - bounds.left(),
            )),
            WrapSide::NextRow,
        )
    }

    // ---- actions --------------------------------------------------------

    fn left(&mut self, _: &InputLeft, _: &mut Window, cx: &mut Context<Self>) {
        if self.selected_range.is_empty() {
            let to = self.previous_boundary(self.cursor_offset());
            self.move_to(to, cx);
        } else {
            self.move_to(self.selected_range.start, cx);
        }
    }
    fn right(&mut self, _: &InputRight, _: &mut Window, cx: &mut Context<Self>) {
        if self.selected_range.is_empty() {
            let to = self.next_boundary(self.cursor_offset());
            self.move_to(to, cx);
        } else {
            self.move_to(self.selected_range.end, cx);
        }
    }
    fn select_left(&mut self, _: &InputSelectLeft, _: &mut Window, cx: &mut Context<Self>) {
        let to = self.previous_boundary(self.cursor_offset());
        self.select_to(to, cx);
    }
    fn select_right(&mut self, _: &InputSelectRight, _: &mut Window, cx: &mut Context<Self>) {
        let to = self.next_boundary(self.cursor_offset());
        self.select_to(to, cx);
    }
    fn word_left_action(&mut self, _: &InputWordLeft, _: &mut Window, cx: &mut Context<Self>) {
        let to = self.word_left(self.cursor_offset());
        self.move_to(to, cx);
    }
    fn word_right_action(&mut self, _: &InputWordRight, _: &mut Window, cx: &mut Context<Self>) {
        let to = self.word_right(self.cursor_offset());
        self.move_to(to, cx);
    }
    fn select_word_left(
        &mut self,
        _: &InputSelectWordLeft,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let to = self.word_left(self.cursor_offset());
        self.select_to(to, cx);
    }
    fn select_word_right(
        &mut self,
        _: &InputSelectWordRight,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let to = self.word_right(self.cursor_offset());
        self.select_to(to, cx);
    }
    fn home(&mut self, _: &InputHome, _: &mut Window, cx: &mut Context<Self>) {
        self.move_to(0, cx);
    }
    fn end(&mut self, _: &InputEnd, _: &mut Window, cx: &mut Context<Self>) {
        let end = self.content.len();
        self.move_to(end, cx);
    }
    fn select_home(&mut self, _: &InputSelectHome, _: &mut Window, cx: &mut Context<Self>) {
        self.select_to(0, cx);
    }
    fn select_end(&mut self, _: &InputSelectEnd, _: &mut Window, cx: &mut Context<Self>) {
        let end = self.content.len();
        self.select_to(end, cx);
    }
    fn backspace(&mut self, _: &InputBackspace, window: &mut Window, cx: &mut Context<Self>) {
        // Vim's normal mode: Backspace moves left.
        if self.vim.is_some() {
            let prev = self.previous_boundary(self.cursor_offset());
            return self.move_to(prev, cx);
        }
        if self.selected_range.is_empty() {
            let prev = self.previous_boundary(self.cursor_offset());
            if prev == self.cursor_offset() {
                return;
            }
            self.select_to(prev, cx);
        }
        self.replace_text_in_range(None, "", window, cx);
    }
    fn delete(&mut self, _: &InputDelete, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected_range.is_empty() {
            let next = self.next_boundary(self.cursor_offset());
            if next == self.cursor_offset() {
                return;
            }
            self.select_to(next, cx);
        }
        self.replace_text_in_range(None, "", window, cx);
    }
    fn delete_word_backward(
        &mut self,
        _: &InputDeleteWordBackward,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.selected_range.is_empty() {
            let to = self.word_left(self.cursor_offset());
            if to == self.cursor_offset() {
                return;
            }
            self.select_to(to, cx);
        }
        self.replace_text_in_range(None, "", window, cx);
    }
    fn select_all_action(&mut self, _: &InputSelectAll, _: &mut Window, cx: &mut Context<Self>) {
        self.select_all(cx);
    }
    fn copy(&mut self, _: &InputCopy, _: &mut Window, cx: &mut Context<Self>) {
        if !self.selected_range.is_empty() && !self.masked {
            cx.write_to_clipboard(ClipboardItem::new_string(
                self.content[self.selected_range.clone()].to_string(),
            ));
        }
    }
    fn cut(&mut self, _: &InputCut, window: &mut Window, cx: &mut Context<Self>) {
        if !self.selected_range.is_empty() && !self.masked {
            cx.write_to_clipboard(ClipboardItem::new_string(
                self.content[self.selected_range.clone()].to_string(),
            ));
            self.replace_text_in_range(None, "", window, cx);
        }
    }
    fn paste(&mut self, _: &InputPaste, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
            self.replace_text_in_range(None, &text, window, cx);
        }
    }
    fn submit(&mut self, _: &InputSubmit, _: &mut Window, cx: &mut Context<Self>) {
        cx.emit(InputEvent::Submit { shift: false });
    }
    fn submit_back(&mut self, _: &InputSubmitBack, _: &mut Window, cx: &mut Context<Self>) {
        cx.emit(InputEvent::Submit { shift: true });
    }
    fn line_break(&mut self, _: &InputLineBreak, window: &mut Window, cx: &mut Context<Self>) {
        self.replace_text_in_range(None, "\n", window, cx);
    }
    fn cancel(&mut self, _: &InputCancel, _: &mut Window, cx: &mut Context<Self>) {
        // Vim mode (`weep.vim.fields`): the first Escape is normal mode, the
        // next one the field's.
        if self.vim.is_none() && self.marked_range.is_none() && crate::vim::fields(cx) {
            let caret = self.content[..self.cursor_offset()].chars().count();
            let (field, at) = crate::vim::FieldVim::escape(&self.content, caret);
            self.vim = Some(field);
            let byte = self.byte_of_char(at);
            return self.move_to(byte, cx);
        }
        self.vim = None;
        cx.emit(InputEvent::Cancel);
    }

    fn byte_of_char(&self, at: usize) -> usize {
        self.content
            .char_indices()
            .nth(at)
            .map_or(self.content.len(), |(i, _)| i)
    }

    /// A key in vim's normal mode (Escape, Enter and the bound keys came
    /// as their actions before): a command on the text, nothing typed.
    fn vim_key_down(&mut self, event: &gpui::KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        if self.vim.is_none() {
            return;
        }
        if !crate::vim::fields(cx) {
            self.vim = None;
            return;
        }
        let Some(key) = crate::vim::key_of(&event.keystroke).filter(|k| !k.ctrl) else {
            return;
        };
        cx.stop_propagation();
        let caret = self.content[..self.cursor_offset()].chars().count();
        let content = self.content.clone();
        let Some(field) = self.vim.as_mut() else {
            return;
        };
        let (text, at, insert) =
            crate::vim::with(cx, |vim, _| field.key(vim, &content, caret, key));
        if insert {
            self.vim = None;
        }
        if text != self.content {
            self.content = field_text(&text, self.is_multiline()).into_owned();
            self.content_changed();
            cx.emit(InputEvent::Changed);
        }
        let byte = self.byte_of_char(at);
        self.move_to(byte, cx);
    }
    fn tab(&mut self, _: &InputTab, _: &mut Window, cx: &mut Context<Self>) {
        if self.pass_tab {
            return cx.propagate();
        }
        cx.emit(InputEvent::Tab { shift: false });
    }
    fn back_tab(&mut self, _: &InputBackTab, _: &mut Window, cx: &mut Context<Self>) {
        if self.pass_tab {
            return cx.propagate();
        }
        cx.emit(InputEvent::Tab { shift: true });
    }

    fn on_mouse_down(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.focus_handle.focus(window, cx);
        self.ensure_rows(window, cx);
        self.is_selecting = true;
        if self.is_multiline() && event.click_count == 2 {
            let at = self.index_for_mouse_position(event.position).0;
            self.select_range(weep_markdown::select::word_at(&self.content, at), cx);
        } else if event.click_count >= 2 {
            self.select_all(cx);
        } else {
            self.move_to_point(event.position, event.modifiers.shift, cx);
        }
    }

    fn on_mouse_up(&mut self, _: &MouseUpEvent, _: &mut Window, cx: &mut Context<Self>) {
        self.finish_selection(cx);
    }

    fn finish_selection(&mut self, cx: &mut Context<Self>) {
        if self.is_selecting && self.is_multiline() {
            cx.notify();
        }
        self.is_selecting = false;
    }

    fn on_mouse_move(
        &mut self,
        event: &MouseMoveEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.is_selecting {
            return;
        }
        // The release may have happened outside the window.
        if event.pressed_button != Some(MouseButton::Left) {
            return self.finish_selection(cx);
        }
        self.ensure_rows(window, cx);
        self.move_to_point(event.position, true, cx);
    }

    fn move_to_point(&mut self, position: Point<Pixels>, select: bool, cx: &mut Context<Self>) {
        let (at, wrap_side) = self.index_for_mouse_position(position);
        if select {
            self.select_to(at, cx);
        } else {
            self.move_to(at, cx);
        }
        if let Some(state) = self.multiline.as_mut() {
            state.wrap_side = wrap_side;
        }
    }

    fn replace(&mut self, range_utf16: Option<Range<usize>>, text: &str) -> Range<usize> {
        let range = range_utf16
            .as_ref()
            .map(|r| self.range_from_utf16(r))
            .or(self.marked_range.take())
            .unwrap_or(self.selected_range.clone());
        let multiline = self.is_multiline();
        let inserted = replace_content(&mut self.content, range, text, multiline);
        self.content_changed();
        self.selection_reversed = false;
        inserted
    }
}

impl EntityInputHandler for TextInput {
    fn text_for_range(
        &mut self,
        range_utf16: Range<usize>,
        actual_range: &mut Option<Range<usize>>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<String> {
        let range = self.range_from_utf16(&range_utf16);
        actual_range.replace(self.range_to_utf16(&range));
        Some(self.content[range].to_string())
    }

    fn selected_text_range(
        &mut self,
        _ignore_disabled_input: bool,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        Some(UTF16Selection {
            range: self.range_to_utf16(&self.selected_range),
            reversed: self.selection_reversed,
        })
    }

    fn marked_text_range(
        &self,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Range<usize>> {
        self.marked_range
            .as_ref()
            .map(|range| self.range_to_utf16(range))
    }

    fn unmark_text(&mut self, _window: &mut Window, _cx: &mut Context<Self>) {
        self.marked_range = None;
    }

    fn replace_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let at = self.replace(range_utf16, new_text).end;
        self.selected_range = at..at;
        cx.emit(InputEvent::Changed);
        cx.notify();
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        new_selected_range_utf16: Option<Range<usize>>,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let marked = self.replace(range_utf16, new_text);
        let at = |i| marked.start + marked_offset(new_text, i);
        self.selected_range = new_selected_range_utf16
            .map(|r| at(r.start)..at(r.end))
            .unwrap_or(marked.end..marked.end);
        self.marked_range = (!marked.is_empty()).then_some(marked);
        cx.emit(InputEvent::Changed);
        cx.notify();
    }

    fn bounds_for_range(
        &mut self,
        range_utf16: Range<usize>,
        bounds: Bounds<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        self.ensure_rows(window, cx);
        let range = self.range_from_utf16(&range_utf16);
        if let Some(state) = self.multiline.as_deref().filter(|_| !self.masked) {
            return state.bounds_for_range(range);
        }
        let layout = self.last_layout.as_ref()?;
        Some(Bounds::from_corners(
            point(
                bounds.left() + layout.x_for_index(self.shown(range.start)),
                bounds.top(),
            ),
            point(
                bounds.left() + layout.x_for_index(self.shown(range.end)),
                bounds.bottom(),
            ),
        ))
    }

    fn character_index_for_point(
        &mut self,
        point: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<usize> {
        if self.is_multiline() {
            self.ensure_rows(window, cx);
            return Some(self.offset_to_utf16(self.index_for_mouse_position(point).0));
        }
        let bounds = self.last_bounds?;
        let layout = self.last_layout.as_ref()?;
        let index = layout.index_for_x(point.x - bounds.left())?;
        Some(self.offset_to_utf16(self.unshown(index)))
    }
}

fn field_context(multiline: bool, selected: bool) -> gpui::KeyContext {
    let mut context = gpui::KeyContext::default();
    context.add("Input");
    if multiline {
        context.add("Multiline");
    }
    if selected {
        context.add("InputSelection");
    }
    context
}

impl Render for TextInput {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .key_context(field_context(self.is_multiline(), self.has_selection()))
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(Self::vim_key_down))
            .on_action(cx.listener(Self::left))
            .on_action(cx.listener(Self::right))
            .on_action(cx.listener(Self::select_left))
            .on_action(cx.listener(Self::select_right))
            .on_action(cx.listener(Self::word_left_action))
            .on_action(cx.listener(Self::word_right_action))
            .on_action(cx.listener(Self::select_word_left))
            .on_action(cx.listener(Self::select_word_right))
            .on_action(cx.listener(Self::home))
            .on_action(cx.listener(Self::end))
            .on_action(cx.listener(Self::select_home))
            .on_action(cx.listener(Self::select_end))
            .on_action(cx.listener(Self::backspace))
            .on_action(cx.listener(Self::delete))
            .on_action(cx.listener(Self::delete_word_backward))
            .on_action(cx.listener(Self::select_all_action))
            .on_action(cx.listener(Self::copy))
            .on_action(cx.listener(Self::cut))
            .on_action(cx.listener(Self::paste))
            .on_action(cx.listener(Self::submit))
            .on_action(cx.listener(Self::submit_back))
            .when(self.is_multiline(), |field| {
                field
                    .on_action(cx.listener(Self::line_break))
                    .on_action(cx.listener(Self::move_row))
            })
            .on_action(cx.listener(Self::cancel))
            .on_action(cx.listener(Self::tab))
            .on_action(cx.listener(Self::back_tab))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::on_mouse_down))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_mouse_move(cx.listener(Self::on_mouse_move))
            .size_full()
            .child(if self.is_multiline() {
                self.multiline_element(cx).into_any_element()
            } else {
                InputElement { input: cx.entity() }.into_any_element()
            })
    }
}

/// Paints the field's text, selection and caret.
struct InputElement {
    input: Entity<TextInput>,
}

/// The shift that keeps the caret (at `caret` px into the text) in a
/// field `field` wide: none while the text fits; else the previous shift,
/// moved only as far as the caret needs, and never past the text's end.
/// `margin` keeps room for the caret at the right edge.
pub fn scroll_to_show(prev: f32, caret: f32, text: f32, field: f32, margin: f32) -> f32 {
    if text + margin <= field {
        return 0.;
    }
    let mut shift = prev;
    if caret - shift > field - margin {
        shift = caret - field + margin;
    }
    if caret < shift {
        shift = caret;
    }
    shift.clamp(0., (text + margin - field).max(0.))
}

struct InputPrepaint {
    line: ShapedLine,
    /// `scroll_to_show`'s shift for this frame.
    scroll: Pixels,
    caret: Option<Pixels>,
    selection: Option<Range<Pixels>>,
    hitbox: Hitbox,
    placeholder: bool,
    /// The tui skin's drawing, when it is on.
    tui: Option<TuiPaint>,
    /// Vim's normal mode: the block caret's width, over the char at the caret.
    block: Option<Pixels>,
}

/// What the tui skin paints besides the text: the field on whole cells.
struct TuiPaint {
    cell: Cell,
    focused: bool,
    /// The cells before the text ([`TextInput::tui_lead`]).
    lead: usize,
    shape: CaretShape,
    /// The char under a block caret, shaped in the field's background.
    under_caret: Option<ShapedLine>,
    /// `›`, shaped in `input_focus_border`.
    mark: Option<ShapedLine>,
}

impl TextInput {
    fn display(
        &self,
        window: &Window,
        cx: &App,
        width: Pixels,
    ) -> (SharedString, TextRun, f32, Option<Cell>) {
        let theme = cx.global::<Theme>();
        let m = cx.global::<Metrics>();
        let placeholder = self.content.is_empty();
        let mut text: SharedString = if placeholder && self.placeholder.contains(['\n', '\r']) {
            field_text(&self.placeholder, false).into_owned().into()
        } else if placeholder {
            self.placeholder.clone()
        } else if self.masked {
            MASK.to_string().repeat(self.content.chars().count()).into()
        } else {
            self.content.clone().into()
        };
        let tui = (Skin::current(cx) == Skin::Tui).then(|| Cell::current(cx));
        let font_size = match tui {
            Some(cell) => cell.font_size,
            None if self.mono => m.ui_font_size,
            None => f32::from(window.rem_size()),
        };
        let mono = self.mono || tui.is_some();
        let font = if mono {
            gpui::font(theme.mono_font.clone())
        } else {
            theme.ui_font.clone()
        };
        let color = if placeholder {
            theme.input_hint
        } else {
            self.color.unwrap_or(theme.input_text)
        };
        let mut run = TextRun {
            len: text.len(),
            font,
            color,
            background_color: None,
            underline: self.marked_range.as_ref().map(|_| gpui::UnderlineStyle {
                thickness: px(1.),
                color: Some(theme.input_text),
                wavy: false,
            }),
            strikethrough: None,
        };
        if placeholder && tui.is_none() && !text.is_empty() {
            let size = px(font_size);
            let room = width.max(px(0.));
            for next in self.short_hints.iter().map(Some).chain([None]) {
                let line = window.text_system().shape_line(
                    text.clone(),
                    size,
                    std::slice::from_ref(&run),
                    None,
                );
                if line.width <= room {
                    break;
                }
                text = match next {
                    Some(hint) => hint.clone(),
                    None => {
                        let mut wrapper = cx.text_system().line_wrapper(run.font.clone(), size);
                        wrapper
                            .truncate_line(
                                text,
                                room,
                                "…",
                                std::slice::from_ref(&run),
                                gpui::TruncateFrom::End,
                            )
                            .0
                    }
                };
                run.len = text.len();
            }
        }
        (text, run, font_size, tui)
    }
}

impl Element for InputElement {
    type RequestLayoutState = ();
    type PrepaintState = InputPrepaint;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let mut style = Style::default();
        style.size.width = gpui::relative(1.).into();
        style.size.height = gpui::relative(1.).into();
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        let theme = cx.global::<Theme>().clone();
        let m = *cx.global::<Metrics>();
        let input = self.input.read(cx);
        let (text, run, font_size, tui) = input.display(window, cx, bounds.size.width);
        let font = run.font.clone();
        let placeholder = input.content.is_empty();
        let line = window
            .text_system()
            .shape_line(text, px(font_size), &[run], None);
        let focused = input.focus_handle.is_focused(window);
        let (mut caret, mut selection) = if placeholder {
            (focused.then_some(px(0.)), None)
        } else {
            let range = input.selected_range.clone();
            let head = input.cursor_offset();
            let sel = (!range.is_empty()).then(|| {
                line.x_for_index(input.shown(range.start))..line.x_for_index(input.shown(range.end))
            });
            (focused.then(|| line.x_for_index(input.shown(head))), sel)
        };
        // Keep the caret in view: the text shifts left once it is longer
        // than the field (whole cells in the tui skin).
        let lead = match tui {
            Some(cell) => input.tui_lead() as f32 * cell.w,
            None => 0.,
        };
        let field_w = f32::from(bounds.size.width) - lead;
        let head_x = if placeholder {
            0.
        } else {
            f32::from(line.x_for_index(input.shown(input.cursor_offset())))
        };
        let margin = tui.map(|c| c.w).unwrap_or(m.caret_width.max(2.));
        let mut shift = scroll_to_show(
            input.scroll_x,
            head_x,
            f32::from(line.width),
            field_w,
            margin,
        );
        if let Some(cell) = tui {
            shift = (shift / cell.w).ceil() * cell.w;
        }
        let scroll = px(shift);
        caret = caret.map(|x| x - scroll);
        selection = selection.map(|r| r.start - scroll..r.end - scroll);
        let block = input.vim.is_some().then(|| {
            let head = input.cursor_offset();
            let next = input.next_boundary(head);
            let w = line.x_for_index(input.shown(next)) - line.x_for_index(input.shown(head));
            if w > px(0.) {
                w
            } else {
                px(font_size * 0.6)
            }
        });
        let tui = tui.map(|cell| {
            // Whole cells: the caret on a cell's edge, the selection in cells.
            let on_grid = |x: Pixels| px((f32::from(x) / cell.w).round() * cell.w);
            caret = caret.map(on_grid);
            selection = selection.take().map(|r| on_grid(r.start)..on_grid(r.end));
            let shape = cx
                .global::<crate::settings::AppSettings>()
                .settings
                .editor_caret_shape()
                .plain();
            let shape = if block.is_some() {
                CaretShape::Block
            } else {
                shape
            };
            let shape_one = |text: String, color: gpui::Hsla, window: &mut Window| {
                let run = TextRun {
                    len: text.len(),
                    font: font.clone(),
                    color,
                    background_color: None,
                    underline: None,
                    strikethrough: None,
                };
                window
                    .text_system()
                    .shape_line(text.into(), px(cell.font_size), &[run], None)
            };
            // A block caret keeps its char readable, the hint's first one
            // included (reverse video, as a terminal draws it).
            let under_caret = (focused && shape == CaretShape::Block)
                .then(|| {
                    if placeholder {
                        input.placeholder.chars().next()
                    } else {
                        input.content[input.cursor_offset()..]
                            .chars()
                            .next()
                            .map(|c| if input.masked { MASK } else { c })
                    }
                })
                .flatten()
                .map(|c| {
                    // The field's own fill, unless the theme leaves it
                    // clear (Fleet's is transparent): then the island's,
                    // as the editor's block caret draws its char.
                    let ink = if theme.input_bg.a > 0.5 {
                        theme.input_bg
                    } else {
                        theme.island_background
                    };
                    shape_one(c.to_string(), ink, window)
                });
            let lead = input.tui_lead();
            let mark = (focused && lead > 0)
                .then(|| shape_one("›".to_string(), theme.input_focus_border, window));
            TuiPaint {
                cell,
                focused,
                lead,
                shape,
                under_caret,
                mark,
            }
        });
        let hitbox = window.insert_hitbox(bounds, HitboxBehavior::Normal);
        InputPrepaint {
            line,
            scroll,
            caret,
            selection,
            hitbox,
            placeholder,
            tui,
            block,
        }
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        let theme = cx.global::<Theme>().clone();
        let m = *cx.global::<Metrics>();
        let focus_handle = self.input.read(cx).focus_handle.clone();
        if let Some(tui) = &prepaint.tui {
            self.paint_tui(bounds, prepaint, tui, &theme, &focus_handle, window, cx);
            return;
        }
        window.handle_input(
            &focus_handle,
            ElementInputHandler::new(bounds, self.input.clone()),
            cx,
        );
        window.set_cursor_style(CursorStyle::IBeam, &prepaint.hitbox);
        let line_height = px(m.ui_font_size * 18. / 13.).round();
        let y = bounds.origin.y + (bounds.size.height - line_height) / 2.;
        let scroll = prepaint.scroll;
        window.with_content_mask(Some(ContentMask { bounds }), |window| {
            if let Some(sel) = &prepaint.selection {
                window.paint_quad(fill(
                    Bounds::new(
                        point(bounds.origin.x + sel.start, y),
                        size(sel.end - sel.start, line_height),
                    ),
                    theme.input_selection,
                ));
            }
            let _ = prepaint.line.paint(
                point(bounds.origin.x - scroll, y),
                line_height,
                TextAlign::Left,
                None,
                window,
                cx,
            );
            if let Some(x) = prepaint.caret {
                // Vim's normal mode: a block over the char, as the editor's.
                let (w, color) = match prepaint.block {
                    Some(w) => (w, theme.input_caret.opacity(0.5)),
                    None => (px(m.caret_width / 2.).max(px(1.)), theme.input_caret),
                };
                window.paint_quad(fill(
                    Bounds::new(point(bounds.origin.x + x, y), size(w, line_height)),
                    color,
                ));
            }
        });
        let line = prepaint.line.clone();
        let placeholder = prepaint.placeholder;
        self.input.update(cx, |input, _| {
            input.last_layout = (!placeholder).then_some(line);
            // The text's own origin, so a click maps to its char.
            input.last_bounds = Some(Bounds::new(
                point(bounds.origin.x - scroll, bounds.origin.y),
                bounds.size,
            ));
            input.scroll_x = f32::from(scroll);
        });
    }
}

impl InputElement {
    /// The field in the tui skin: a row of cells on `input_bg`, the `›`
    /// cell, the text at the grid's size, the selection in whole cells and
    /// the caret drawn as the editor's (`editor.caretShape`) on a cell.
    #[allow(clippy::too_many_arguments)]
    fn paint_tui(
        &mut self,
        bounds: Bounds<Pixels>,
        prepaint: &InputPrepaint,
        tui: &TuiPaint,
        theme: &Theme,
        focus_handle: &FocusHandle,
        window: &mut Window,
        cx: &mut App,
    ) {
        let m = *cx.global::<Metrics>();
        let cell = tui.cell;
        window.paint_quad(fill(bounds, theme.input_bg));
        let lead = cell.cols(tui.lead);
        let text_bounds = Bounds::new(
            point(bounds.origin.x + lead, bounds.origin.y),
            size((bounds.size.width - lead).max(px(0.)), bounds.size.height),
        );
        window.handle_input(
            focus_handle,
            ElementInputHandler::new(text_bounds, self.input.clone()),
            cx,
        );
        window.set_cursor_style(CursorStyle::IBeam, &prepaint.hitbox);
        let h = px(cell.h);
        let y = bounds.origin.y + ((bounds.size.height - h) / 2.).floor();
        let x0 = text_bounds.origin.x;
        if let Some(mark) = &tui.mark {
            let _ = mark.paint(
                point(bounds.origin.x, y),
                h,
                TextAlign::Left,
                None,
                window,
                cx,
            );
        }
        let scroll = prepaint.scroll;
        if let Some(sel) = &prepaint.selection {
            window.paint_quad(fill(
                Bounds::new(point(x0 + sel.start, y), size(sel.end - sel.start, h)),
                theme.input_selection,
            ));
        }
        window.with_content_mask(
            Some(ContentMask {
                bounds: text_bounds,
            }),
            |window| {
                let _ = prepaint.line.paint(
                    point(x0 - scroll, y),
                    h,
                    TextAlign::Left,
                    None,
                    window,
                    cx,
                );
            },
        );
        if let (Some(x), true) = (prepaint.caret, tui.focused) {
            let at = point(x0 + x, y);
            match tui.shape {
                CaretShape::Line | CaretShape::Thin => {
                    let w = 2. * crate::skin::stroke(window, &m);
                    // Before the hint, the bar ends on the text's first cell
                    // edge (in the prompt's cell), so the hint stays whole.
                    let at = if prepaint.placeholder {
                        point(at.x - px(w), at.y)
                    } else {
                        at
                    };
                    window.paint_quad(fill(Bounds::new(at, size(px(w), h)), theme.input_caret));
                }
                CaretShape::Block | CaretShape::Outline => {
                    window.paint_quad(fill(
                        Bounds::new(at, size(px(cell.w), h)),
                        theme.input_caret,
                    ));
                    if let Some(under) = &tui.under_caret {
                        let _ = under.paint(at, h, TextAlign::Left, None, window, cx);
                    }
                }
                CaretShape::Underline => {
                    let uh = (cell.h / 5.).round().max(1.);
                    window.paint_quad(fill(
                        Bounds::new(point(at.x, y + h - px(uh)), size(px(cell.w), px(uh))),
                        theme.input_caret,
                    ));
                }
            }
        }
        let line = prepaint.line.clone();
        let placeholder = prepaint.placeholder;
        self.input.update(cx, |input, _| {
            input.last_layout = (!placeholder).then_some(line);
            input.last_bounds = Some(Bounds::new(
                point(text_bounds.origin.x - scroll, text_bounds.origin.y),
                text_bounds.size,
            ));
            input.scroll_x = f32::from(scroll);
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(not(target_os = "macos"))]
    #[test]
    fn editing_keys_stay_in_the_focused_field() {
        use crate::actions::{DeleteFile, RunDeleteConfiguration};
        use gpui::{KeyContext, Keymap, Keystroke};
        use std::any::TypeId;

        let mut keys = Vec::from_iter(field_keys());
        keys.extend(submit_keys());
        keys.extend([
            KeyBinding::new("shift-delete", DeleteFile, Some("Workspace")),
            KeyBinding::new("shift-delete", RunDeleteConfiguration, Some("Popup")),
        ]);
        let keymap = Keymap::new(keys);
        let tree = ["Workspace", "FileTree"].map(|s| KeyContext::parse(s).unwrap());
        let action = |stack: &[KeyContext], chord: &'static str| {
            let typed = [Keystroke::parse(chord).unwrap()];
            let (matches, _) = keymap.bindings_for_input(&typed, stack);
            matches[0].action().as_any().type_id()
        };
        assert_eq!(action(&tree, "shift-delete"), TypeId::of::<DeleteFile>());
        let mut run = [
            KeyContext::parse("Workspace").unwrap(),
            KeyContext::parse("Popup RunPopup").unwrap(),
            field_context(false, false),
        ];
        assert_eq!(
            action(&run, "shift-delete"),
            TypeId::of::<RunDeleteConfiguration>()
        );
        run[2] = field_context(false, true);
        assert_eq!(action(&run, "shift-delete"), TypeId::of::<InputCut>());
        for (field, enter) in [
            ("Input", TypeId::of::<InputSubmit>()),
            ("Input Multiline", TypeId::of::<InputLineBreak>()),
        ] {
            let mut stack = tree.to_vec();
            stack.push(KeyContext::parse(field).unwrap());
            for (key, expected) in [
                ("enter", enter),
                ("ctrl-insert", TypeId::of::<InputCopy>()),
                ("shift-insert", TypeId::of::<InputPaste>()),
                ("shift-delete", TypeId::of::<InputCut>()),
                ("delete", TypeId::of::<InputDelete>()),
                ("backspace", TypeId::of::<InputBackspace>()),
                ("shift-backspace", TypeId::of::<InputBackspace>()),
                ("escape", TypeId::of::<InputCancel>()),
                ("tab", TypeId::of::<InputTab>()),
                ("shift-tab", TypeId::of::<InputBackTab>()),
            ] {
                assert_eq!(action(&stack, key), expected, "{field} {key}");
            }
        }
    }

    #[test]
    fn multiline_keeps_paragraphs_and_single_line_flattens_them() {
        let text = "Тема\r\n\r\nA🙂\rB\n";
        assert_eq!(field_text(text, true), "Тема\n\nA🙂\nB\n");
        assert_eq!(field_text(text, false), "Тема  A🙂 B ");
        assert_eq!(utf16_offset("🙂Я", 2), 4);
        assert_eq!(utf16_offset("🙂Я", 3), 6);
    }

    #[test]
    fn editing_across_a_paragraph_keeps_the_caret_on_a_byte_boundary() {
        let mut content = String::from("Я🙂!");
        let added = replace_content(&mut content, 2..6, "\r\n\r\nOK", true);
        assert_eq!(content, "Я\n\nOK!");
        assert_eq!(added, 2..6);
        assert_eq!(replace_content(&mut content, 2..4, "", true), 2..2);
        assert_eq!(content, "ЯOK!");
        assert_eq!(replace_content(&mut content, 2..2, "\n", true), 2..3);
        assert_eq!(content, "Я\nOK!");
    }

    #[test]
    fn ime_selection_uses_utf16_positions_before_crlf_normalization() {
        let text = "Я\r\n🙂\r\nZ";
        let normalized = field_text(text, true);
        let offsets = |a, b| marked_offset(text, a)..marked_offset(text, b);
        assert_eq!(&normalized[offsets(3, 5)], "🙂");
        assert_eq!(&normalized[offsets(5, 7)], "\n");
        assert_eq!(&normalized[offsets(7, 8)], "Z");
        assert_eq!(marked_offset(text, usize::MAX), normalized.len());
    }

    #[test]
    fn multiline_submits_only_on_the_platform_chord() {
        let action = |context, key| {
            let context = gpui::KeyContext::parse(context).unwrap();
            let matching = submit_keys()
                .into_iter()
                .filter(|binding| {
                    binding
                        .predicate()
                        .unwrap()
                        .eval(std::slice::from_ref(&context))
                        && binding.match_keystrokes(&[gpui::Keystroke::parse(key).unwrap()])
                            == Some(false)
                })
                .map(|binding| binding.action().as_any().type_id())
                .collect::<Vec<_>>();
            assert_eq!(matching.len(), 1);
            matching[0]
        };
        use std::any::TypeId;
        let chord = if cfg!(target_os = "macos") {
            "cmd-enter"
        } else {
            "ctrl-enter"
        };
        for key in ["enter", "shift-enter"] {
            assert_eq!(
                action("Input Multiline", key),
                TypeId::of::<InputLineBreak>()
            );
        }
        assert_eq!(
            action("Input Multiline", chord),
            TypeId::of::<InputSubmit>()
        );
        assert_eq!(action("Input", chord), TypeId::of::<InputSubmit>());
        let search =
            ["Popup Goto TextSearchPopup", "Input"].map(|c| gpui::KeyContext::parse(c).unwrap());
        let keys = [gpui::Keystroke::parse(chord).unwrap()];
        assert!(!submit_keys().iter().any(|binding| {
            binding.predicate().unwrap().eval(&search)
                && binding.match_keystrokes(&keys) == Some(false)
        }));
        assert_eq!(action("Input", "enter"), TypeId::of::<InputSubmit>());
        assert_eq!(
            action("Input", "shift-enter"),
            TypeId::of::<InputSubmitBack>()
        );
    }

    #[test]
    fn a_masked_field_maps_offsets_by_chars() {
        // "pä§" is 1 + 2 + 2 bytes; each paints as a 3-byte bullet.
        let text = "pä§";
        assert_eq!(masked_offset(text, 0), 0);
        assert_eq!(masked_offset(text, 1), 3);
        assert_eq!(masked_offset(text, 3), 6);
        assert_eq!(masked_offset(text, 5), 9);
        assert_eq!(unmasked_offset(text, 0), 0);
        assert_eq!(unmasked_offset(text, 3), 1);
        assert_eq!(unmasked_offset(text, 6), 3);
        assert_eq!(unmasked_offset(text, 9), 5);
        assert_eq!(unmasked_offset(text, 30), 5);
    }

    #[test]
    fn the_caret_stays_in_the_field() {
        // Text that fits never shifts.
        assert_eq!(scroll_to_show(30., 50., 90., 100., 2.), 0.);
        // The caret at the end of a long text: its end shows.
        assert_eq!(scroll_to_show(0., 300., 300., 100., 2.), 202.);
        // The caret moving left inside the view leaves the shift.
        assert_eq!(scroll_to_show(202., 250., 300., 100., 2.), 202.);
        // Past the view's left edge: the view follows it.
        assert_eq!(scroll_to_show(202., 120., 300., 100., 2.), 120.);
        assert_eq!(scroll_to_show(120., 0., 300., 100., 2.), 0.);
        // Never past the text's end (the text got shorter).
        assert_eq!(scroll_to_show(202., 150., 150., 100., 2.), 52.);
    }
}
