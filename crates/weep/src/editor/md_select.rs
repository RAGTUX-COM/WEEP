//! The toolbar over a selection in a Markdown file, after the JetBrains
//! IDEs' floating toolbar (the owner's recording of RustRover, 2026-12-21;
//! Fleet 1.48 has none): the line's heading level, bold, italic,
//! strikethrough, code, link, and the three lists. Its "Add Note for Agent"
//! is not WEEP's.
//!
//! It shows over a selection made with the mouse (a drag, a double click),
//! once the button is up, in a Markdown file with one selection, and stays
//! while that selection is not empty, through its own edits; Escape shuts
//! it for the selection it is on. `weep.markdown.selectionToolbar` turns it
//! off. It sits above the selection's first row, below its last one where
//! there is no room above.
//!
//! Each button runs an action by its id through the keymap's table, as a
//! key would: Fleet's `markdown/*` edits and WEEP's own
//! `weep/markdown/set-heading-*` and `toggle-*-list`
//! (`weep_markdown::edit`, run by `workspace/markdown.rs`). Behaviour only:
//! the sizes are the table toolbar's (`md_table.rs`), the colours Fleet's
//! tokens, the words and icons WEEP's own; the tui skin draws a row of
//! marks.

use super::*;
use crate::skin::{Cell as GridCell, Skin};
use gpui::AnyElement;

/// The toolbar's gap to the selection's row (WEEP's estimate).
const GAP: f32 = 6.;

/// The view's toolbar state.
#[derive(Default)]
pub(super) struct SelectToolbar {
    /// A mouse button went up since the selection was last empty.
    armed: bool,
    /// The heading menu is open.
    menu: bool,
    /// Escape shut it on these selections.
    shut: Option<Vec<Range<usize>>>,
    /// It was drawn in the last frame.
    shown: bool,
}

/// What a button shows.
#[derive(Clone, Copy)]
enum Face {
    Icon(&'static str),
    Bold,
    Italic,
    Struck,
}

/// The buttons after the heading: an action's id, its face and its mark on
/// the tui grid; `None` a separator.
const BUTTONS: &[Option<(&str, Face, &str)>] = &[
    Some(("markdown/toggle-bold", Face::Bold, "B")),
    Some(("markdown/toggle-italic", Face::Italic, "I")),
    Some(("markdown/toggle-strikethrough", Face::Struck, "S")),
    Some(("markdown/create-code", Face::Icon("weep/md-code"), "<>")),
    Some(("markdown/create-link", Face::Icon("weep/md-link"), "@")),
    None,
    Some((
        "weep/markdown/toggle-bullet-list",
        Face::Icon("weep/list-bullet"),
        "\u{2022}",
    )),
    Some((
        "weep/markdown/toggle-numbered-list",
        Face::Icon("weep/list-numbered"),
        "1.",
    )),
    Some((
        "weep/markdown/toggle-task-list",
        Face::Icon("weep/list-task"),
        "\u{2611}",
    )),
];

/// The heading menu's rows: a level's action and its name.
pub(super) const HEADINGS: [(&str, &str); 7] = [
    ("weep/markdown/set-paragraph", "Paragraph"),
    ("weep/markdown/set-heading-1", "Heading 1"),
    ("weep/markdown/set-heading-2", "Heading 2"),
    ("weep/markdown/set-heading-3", "Heading 3"),
    ("weep/markdown/set-heading-4", "Heading 4"),
    ("weep/markdown/set-heading-5", "Heading 5"),
    ("weep/markdown/set-heading-6", "Heading 6"),
];

/// Whether the toolbar shows: a mouse made the one selection, which is not
/// empty, and no button is still down.
pub(super) fn shows(armed: bool, dragging: bool, selections: &[Range<usize>]) -> bool {
    armed && !dragging && selections.len() == 1 && !selections[0].is_empty()
}

/// Where the toolbar goes: its left and top, in the view. Above the
/// selection's first row (`rows.0` its top), `gap` clear of it, or below
/// its last row (`rows.1` its bottom) when that would be over `min_top`;
/// its left at `x`, pulled in so that `width` fits the view's `view_width`.
pub(super) fn place(
    rows: (f32, f32),
    x: f32,
    (width, height): (f32, f32),
    gap: f32,
    min_top: f32,
    view_width: f32,
) -> (f32, f32) {
    let above = rows.0 - gap - height;
    let top = if above >= min_top {
        above
    } else {
        rows.1 + gap
    };
    (x.min(view_width - width).max(0.), top)
}

impl EditorView {
    /// A mouse button went up: a selection it left may show the toolbar.
    pub(super) fn md_select_mouse_up(&mut self) {
        self.md_select.armed = true;
    }

    /// Escape: the toolbar shut, if it was open.
    pub(super) fn md_select_close(&mut self, cx: &mut Context<Self>) -> bool {
        if !self.md_select.shown {
            return false;
        }
        if self.md_select.menu {
            self.md_select.menu = false;
        } else {
            self.md_select.shut = Some(self.selection_ranges(cx));
        }
        self.md_select.shown = false;
        cx.notify();
        true
    }

    /// The toolbar over the selection, and its heading menu when open.
    pub(super) fn render_md_select(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        self.md_select.shown = false;
        let selections = self.selection_ranges(cx);
        if selections.iter().all(|s| s.is_empty()) {
            // The next selection waits for its own mouse up.
            self.md_select = SelectToolbar::default();
            return Vec::new();
        }
        if self
            .md_select
            .shut
            .as_ref()
            .is_some_and(|s| *s != selections)
        {
            self.md_select.shut = None;
        }
        let on = cx
            .global::<AppSettings>()
            .settings
            .bool("weep.markdown.selectionToolbar")
            .unwrap_or(true);
        if !on
            || self.language(cx) != Some(Language::Markdown)
            || self.read_only
            || self.bare
            || self.embed.is_some()
            || self.md_select.shut.is_some()
            || !shows(self.md_select.armed, self.dragging, &selections)
        {
            self.md_select.menu = false;
            return Vec::new();
        }
        let selection = selections[0].clone();
        let theme = cx.global::<Theme>().clone();
        let m = *cx.global::<Metrics>();
        let tui = (Skin::current(cx) == Skin::Tui).then(|| GridCell::current(cx));
        let lh = self.line_height();
        let first = self.char_bounds(selection.start, true, window, cx);
        let last = self.char_bounds(selection.end, true, window, cx);
        let level = {
            let text = self.document.read(cx).buffer.text();
            weep_markdown::heading_level(&text, selection.start)
        };
        let label = HEADINGS[level.min(6)].1;
        let (height, pad, gap, button) = match tui {
            Some(cell) => (px(cell.h), px(0.), px(0.), px(cell.h)),
            None => (
                px(m.file_status_size + 2. * m.corner_count_gap) + px(2.),
                px(m.corner_count_gap),
                px(m.corner_gap / 2.),
                px(m.file_status_size),
            ),
        };
        // The width, near enough to keep the toolbar inside the view.
        let label_width = match tui {
            Some(cell) => cell.cols(label.chars().count() + 3),
            None => px(m.ui_font_size * 0.62 * 9. + m.icon_size + 3. * m.corner_count_gap),
        };
        let buttons = BUTTONS.iter().flatten().count() as f32;
        let width = match tui {
            Some(cell) => label_width + cell.cols(BUTTONS.len() * 3),
            None => {
                label_width + (button + gap) * buttons + px(2. * (m.corner_gap + 1.)) + pad * 2.
            }
        };
        let row_gap = match tui {
            Some(_) => px(0.),
            None => px(GAP * m.zoom),
        };
        let (left, top) = place(
            (f32::from(first.origin.y), f32::from(last.origin.y + lh)),
            f32::from(first.origin.x),
            (f32::from(width), f32::from(height)),
            f32::from(row_gap),
            f32::from(self.top_inset),
            f32::from(self.last_bounds.size.width),
        );
        let hover = theme.problems_weak_tag_bg;
        let run = |id: &'static str| {
            move |this: &mut Self, window: &mut Window, cx: &mut Context<Self>| {
                this.md_select.menu = false;
                if let Some(action) = crate::keymap::action_for(id) {
                    window.dispatch_action(action, cx);
                }
                cx.notify();
            }
        };
        type Tip = Box<dyn Fn(&mut Window, &mut App) -> gpui::AnyView>;
        let tip_of = |id: &str, cx: &App| -> Tip {
            let title = crate::keymap::action_title(id);
            match crate::keymap::hint_for(cx, id) {
                Some(chord) => Box::new(Tooltip::with_shortcut(title, chord)),
                None => Box::new(Tooltip::text(title)),
            }
        };

        // The heading: the line's level, a click opens the levels.
        let menu_open = self.md_select.menu;
        let heading = div()
            .id("md-select-heading")
            .h(button)
            .flex()
            .items_center()
            .cursor_pointer()
            .when(menu_open, |d| d.bg(hover))
            .hover(move |s| s.bg(hover))
            .on_click(cx.listener(|this, _, _, cx| {
                this.md_select.menu = !this.md_select.menu;
                cx.notify();
            }));
        let heading = match tui {
            Some(cell) => heading
                .w(label_width)
                .px(px(cell.w / 2.))
                .child(format!("{label} \u{25be}"))
                .into_any_element(),
            None => heading
                .px(px(m.corner_count_gap))
                .gap(px(m.corner_count_gap))
                .rounded(px(m.file_status_radius))
                .child(label)
                .child(crate::assets::icon(
                    "expui/general/chevronDown",
                    m.icon_size,
                    theme.text_secondary,
                ))
                .into_any_element(),
        };
        let separator = |tui: Option<GridCell>| match tui {
            Some(cell) => div().w(px(cell.w)).into_any_element(),
            None => div()
                .w(px(1.))
                .h(px(m.file_status_size * 0.75))
                .mx(px(m.corner_gap / 2.))
                .bg(theme.popup_border)
                .into_any_element(),
        };
        let mut row = div()
            .flex()
            .items_center()
            .gap(gap)
            .px(pad)
            .child(heading)
            .child(separator(tui));
        for (i, entry) in BUTTONS.iter().enumerate() {
            let Some((id, face, mark)) = *entry else {
                row = row.child(separator(tui));
                continue;
            };
            let tip = tip_of(id, cx);
            let act = run(id);
            let el = div()
                .id(ElementId::NamedInteger("md-select-button".into(), i as u64))
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .hover(move |s| s.bg(hover))
                .tooltip(move |w, cx| tip(w, cx))
                .on_click(cx.listener(move |this, _, window, cx| act(this, window, cx)));
            row = row.child(match tui {
                Some(cell) => el
                    .w(cell.cols(mark.chars().count() + 1))
                    .h(px(cell.h))
                    .child(mark)
                    .into_any_element(),
                None => {
                    let el = el.size(button).rounded(px(m.file_status_radius));
                    match face {
                        Face::Icon(path) => el
                            .child(crate::assets::icon(path, m.icon_size, theme.text_secondary))
                            .into_any_element(),
                        Face::Bold => el
                            .font_weight(gpui::FontWeight::BOLD)
                            .child("B")
                            .into_any_element(),
                        Face::Italic => el.italic().child("I").into_any_element(),
                        Face::Struck => el.line_through().child("S").into_any_element(),
                    }
                }
            });
        }
        let frame = |el: gpui::Stateful<gpui::Div>| {
            let el = el
                .absolute()
                .occlude()
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .bg(theme.popup_bg)
                .font_family(theme.ui_font.clone())
                .text_size(px(m.ui_font_size))
                .text_color(theme.text_secondary);
            match tui {
                Some(_) => el,
                None => el
                    .rounded(px(m.file_status_radius * 1.5))
                    .border_1()
                    .border_color(theme.popup_border)
                    .shadow(super::problems::shadow(&theme, &m)),
            }
        };
        let mut out = vec![frame(div().id("md-select-toolbar"))
            .left(px(left))
            .top(px(top))
            .h(height)
            .flex()
            .items_center()
            .child(row)
            .into_any_element()];
        if menu_open {
            let row_height = match tui {
                Some(cell) => px(cell.h),
                None => px(m.file_status_size + 2.),
            };
            let mut menu = frame(div().id("md-select-headings"))
                .left(px(left))
                .top(px(top) + height + px(if tui.is_some() { 0. } else { 2. }))
                .flex()
                .flex_col()
                .p(pad);
            for (i, (id, name)) in HEADINGS.into_iter().enumerate() {
                let act = run(id);
                let current = i == level;
                menu = menu.child(
                    div()
                        .id(ElementId::NamedInteger("md-select-level".into(), i as u64))
                        .h(row_height)
                        .px(px(m.corner_count_gap * 2.))
                        .flex()
                        .items_center()
                        .cursor_pointer()
                        .when(tui.is_none(), |d| d.rounded(px(m.file_status_radius)))
                        .when(current, |d| d.text_color(theme.text_primary).bg(hover))
                        .hover(move |s| s.bg(hover))
                        .on_click(cx.listener(move |this, _, window, cx| act(this, window, cx)))
                        .child(name),
                );
            }
            out.push(menu.into_any_element());
        }
        self.md_select.shown = true;
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[allow(clippy::single_range_in_vec_init)]
    fn it_shows_over_one_selection_a_mouse_made() {
        let (word, caret) = (vec![3usize..9], vec![3usize..3]);
        assert!(shows(true, false, &word));
        // Still dragging, made with keys, empty, or more than one.
        assert!(!shows(true, true, &word));
        assert!(!shows(false, false, &word));
        assert!(!shows(true, false, &caret));
        assert!(!shows(true, false, &[3..9, 12..14]));
    }

    #[test]
    fn it_sits_above_the_selection_or_below_without_room() {
        // Above the first row, its gap clear.
        assert_eq!(
            place((100., 144.), 40., (300., 30.), 6., 0., 800.),
            (40., 64.)
        );
        // No room above: under the last row.
        assert_eq!(
            place((20., 64.), 40., (300., 30.), 6., 0., 800.),
            (40., 70.)
        );
        // Under the sticky lines' band it goes below too.
        assert_eq!(
            place((100., 122.), 40., (300., 30.), 6., 70., 800.),
            (40., 128.)
        );
        // Pulled in from the right edge, never past the left.
        assert_eq!(place((100., 122.), 700., (300., 30.), 6., 0., 800.).0, 500.);
        assert_eq!(place((100., 122.), 10., (300., 30.), 6., 0., 200.).0, 0.);
    }

    #[test]
    fn every_button_and_level_is_an_action() {
        for (id, _, _) in BUTTONS.iter().flatten() {
            assert!(crate::keymap::action_for(id).is_some(), "{id}");
        }
        for (id, _) in HEADINGS {
            assert!(crate::keymap::action_for(id).is_some(), "{id}");
        }
    }
}
