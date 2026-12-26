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

pub fn panel_label(text: SharedString, selected: bool, m: &crate::theme::Metrics) -> Div {
    let size =
        (m.panel_tab_label_size > m.ui_font_size).then_some(gpui::px(m.panel_tab_label_size));
    tab_text(text, selected, size)
}

pub fn scope_label(text: SharedString, selected: bool, m: &crate::theme::Metrics) -> Div {
    tab_text(text, selected, Some(gpui::px(m.settings_scope_label_size)))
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
                    .justify_center()
                    .font_weight(if selected {
                        FontWeight::SEMIBOLD
                    } else {
                        crate::theme::UI_LABEL_WEIGHT
                    })
                    .child(
                        div()
                            .min_w_0()
                            .overflow_hidden()
                            .child(crate::label::fitted(text)),
                    ),
            )
        })
}
