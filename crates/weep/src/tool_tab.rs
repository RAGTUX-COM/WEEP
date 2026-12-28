//! A text tab's label (the editor's tabs, the panels' tool tabs), as wide
//! selected as not.

use gpui::{div, prelude::*, Div, FontWeight, SharedString};

/// The label lays out its text semibold in both states, as the selected
/// tab shows it. The unselected label is centred over the same box, so
/// switching tabs never shifts their neighbours. Both labels inherit
/// italic and strikethrough.
pub fn label(text: SharedString, selected: bool) -> Div {
    tab_text(text, selected, None)
}

pub fn panel_label(
    text: SharedString,
    selected: bool,
    theme: &crate::theme::Theme,
    m: &crate::theme::Metrics,
    window: &gpui::Window,
) -> Div {
    if m.panel_tab_label_size <= m.ui_font_size {
        return label(text, selected);
    }
    let text = crate::label::single_line(text);
    let mut run = window.text_style().to_run(text.len());
    run.font = theme.ui_font.clone();
    let width = window
        .text_system()
        .shape_line(text.clone(), gpui::px(m.panel_tab_label_size), &[run], None)
        .width;
    // Semibold can still be wider, e.g. for a Search query of just punctuation.
    tab_text(text, selected, Some(window.rem_size())).min_w(width.ceil())
}

pub fn search_label(text: SharedString, selected: bool, window: &gpui::Window) -> Div {
    flexible_label(crate::label::single_line(text), selected, window.rem_size())
}

pub fn scope_label(text: SharedString, selected: bool, m: &crate::theme::Metrics) -> Div {
    flexible_label(text, selected, gpui::px(m.settings_scope_label_size))
}

fn flexible_label(text: SharedString, selected: bool, size: gpui::Pixels) -> Div {
    tab_text(text, selected, Some(size))
        .min_w_0()
        .flex_shrink(1.)
        .overflow_hidden()
}

fn tab_text(text: SharedString, selected: bool, reserve: Option<gpui::Pixels>) -> Div {
    let overlay = !selected || reserve.is_some();
    div()
        .relative()
        .flex_shrink_0()
        .whitespace_nowrap()
        .child(
            div()
                .font_weight(FontWeight::SEMIBOLD)
                .when_some(reserve, |d, s| d.text_size(s))
                .when(overlay, |d| d.invisible())
                .child(text.clone()),
        )
        .when(overlay, |d| {
            d.child(
                div()
                    .absolute()
                    .inset_0()
                    .flex()
                    .items_center()
                    .text_center()
                    .font_weight(if selected {
                        FontWeight::SEMIBOLD
                    } else {
                        crate::theme::UI_LABEL_WEIGHT
                    })
                    .child(
                        div()
                            .w_full()
                            .overflow_hidden()
                            .child(crate::label::fitted(text)),
                    ),
            )
        })
}
