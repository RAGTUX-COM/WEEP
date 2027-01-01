use super::EditorView;
use crate::file_states::{big_file_text, file_size, reveal_text, OPEN_ASSOCIATED};
use crate::skin::{Cell, Skin};
use crate::theme::{Metrics, Theme};
use gpui::{
    container_query, div, prelude::*, px, AnyElement, Context, KeyDownEvent, MouseButton,
    ScrollHandle, Window,
};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Choice {
    Preview,
    Reveal,
    Open,
}

const CHOICES: [Choice; 3] = [Choice::Preview, Choice::Reveal, Choice::Open];
const HEADING_ROWS: usize = 1;

impl Choice {
    fn label(self, bytes: u64, fits: impl Fn(&str) -> bool) -> String {
        match self {
            Choice::Preview => crate::file_states::preview_label(bytes),
            Choice::Reveal => reveal_text(),
            Choice::Open if fits(OPEN_ASSOCIATED) => OPEN_ASSOCIATED.into(),
            Choice::Open => "Open externally".into(),
        }
    }
}

#[derive(Default)]
pub(super) struct FileActions {
    selected: usize,
    scroll: ScrollHandle,
}

impl EditorView {
    fn choose_file_action(&self, action: Choice, cx: &mut Context<Self>) {
        let Some(path) = self.path(cx) else { return };
        match action {
            Choice::Preview => cx.emit(super::EditorEvent::PreviewFile),
            Choice::Reveal => cx.reveal_path(&path),
            Choice::Open => cx.open_with_system(&path),
        }
    }

    fn file_key(&mut self, e: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let key = &e.keystroke;
        let mods = key.modifiers;
        if mods.control || mods.platform || mods.alt || mods.function {
            return;
        }
        let Some(actions) = &mut self.big_file else {
            return;
        };
        match (key.key.as_str(), mods.shift) {
            ("enter" | "space", false) => {
                let action = CHOICES[actions.selected];
                self.choose_file_action(action, cx);
            }
            ("up", false) | ("tab", true) | ("down" | "tab", false) => {
                let back = key.key == "up" || mods.shift;
                let step = if back { CHOICES.len() - 1 } else { 1 };
                actions.selected = (actions.selected + step) % CHOICES.len();
                actions
                    .scroll
                    .scroll_to_item(HEADING_ROWS + actions.selected);
                cx.notify();
            }
            _ => return,
        }
        cx.stop_propagation();
    }

    pub(super) fn render_big_file(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let bytes = self.document.read(cx).too_big()?;
        let actions = self.big_file.get_or_insert_default();
        let scroll = actions.scroll.clone();
        let focused = self.focus_handle.is_focused(window);
        let selected = focused.then_some(CHOICES[actions.selected]);
        let cell = (Skin::current(cx) == Skin::Tui).then(|| Cell::current(cx));
        let activate = CHOICES.map(|action| {
            cx.listener(move |this, _: &gpui::ClickEvent, _, cx| {
                this.choose_file_action(action, cx);
            })
        });
        let content = container_query(move |bounds, window, cx| {
            let m = cx.global::<Metrics>();
            let theme = cx.global::<Theme>();
            let width = bounds.width - px(2. * m.big_file_link_pad_x + 2.);
            let fits = |text: &str| match cell {
                Some(c) => c.cols(Cell::text_cols(text)) <= width,
                None => px(theme.ui_text_width(text, window).ceil()) <= width,
            };
            let line = cell.map_or(m.big_file_line, |c| c.h);
            let block = px(line * (HEADING_ROWS + CHOICES.len()) as f32);
            let (icon_height, gap, pad) = match cell {
                Some(c) => (2. * c.h, c.h, 0.),
                None => (
                    m.big_file_icon + m.big_file_icon_gap,
                    m.big_file_links_gap,
                    (m.editor_tab_bar_height - 2. * m.zoom).max(0.),
                ),
            };
            let roomy = bounds.height >= block + px(icon_height + gap + pad);
            let warning = big_file_text(bytes);
            let message = if fits(&warning) && bounds.height >= block {
                warning
            } else {
                let size = file_size(bytes);
                let short = format!("Large file ({size})");
                if fits(&short) {
                    short
                } else {
                    size
                }
            };
            let heading = div()
                .flex()
                .flex_col()
                .flex_shrink_0()
                .items_center()
                .max_w_full()
                .text_color(theme.text_primary)
                .when(roomy, |d| match cell {
                    Some(c) => d.child(div().h(c.rows(2)).text_color(theme.icon_red).child("(!)")),
                    None => d.child(div().h(px(icon_height)).child(crate::assets::icon(
                        "expui/status/errorOutline",
                        m.big_file_icon,
                        theme.icon_red,
                    ))),
                })
                .when(bounds.height >= block + px(gap), |d| d.mb(px(gap)))
                .child(crate::label::wrapped(message, None));
            let links =
                CHOICES
                    .into_iter()
                    .zip(activate)
                    .enumerate()
                    .map(|(i, (action, on_click))| {
                        let outlined = selected == Some(action);
                        div()
                            .id(("file-action", i))
                            .max_w_full()
                            .flex_shrink_0()
                            .cursor_pointer()
                            .text_color(theme.link)
                            .hover(|s| s.underline())
                            .map(|d| match cell {
                                Some(_) => d.when(outlined, |d| d.bg(theme.list_bg_focused)),
                                None => d
                                    .px(px(m.big_file_link_pad_x))
                                    .line_height((px(line) - px(2.)).max(px(1.)))
                                    .border_1()
                                    .rounded(px(m.button_radius / 2.))
                                    .border_color(if outlined {
                                        theme.border_focused
                                    } else {
                                        gpui::transparent_black()
                                    }),
                            })
                            .child(crate::label::wrapped(action.label(bytes, fits), None))
                            .on_click(on_click)
                    });
            div()
                .size_full()
                .overflow_hidden()
                .flex()
                .flex_col()
                .justify_center()
                .when(roomy, |d| d.pb(px(pad)))
                .child(
                    div()
                        .id("big-file-actions")
                        .w_full()
                        .min_h_0()
                        .flex()
                        .flex_col()
                        .items_center()
                        .overflow_y_scroll()
                        .track_scroll(&scroll)
                        .text_center()
                        .map(|d| match cell {
                            Some(c) => d
                                .font_family(theme.mono_font.clone())
                                .text_size(px(c.font_size)),
                            None => theme.ui_text(d),
                        })
                        .line_height(px(line))
                        .child(heading)
                        .children(links),
                )
        });
        Some(
            div()
                .key_context("BigFile")
                .track_focus(&self.focus_handle)
                .on_key_down(cx.listener(Self::file_key))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, window, cx| this.focus_handle.focus(window, cx)),
                )
                .size_full()
                .child(content)
                .into_any_element(),
        )
    }
}
