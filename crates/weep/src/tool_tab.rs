//! A text tab's label (the editor's tabs, the panels' tool tabs), as wide
//! selected as not.

use gpui::{div, prelude::*, Div, FontWeight, SharedString};

/// The label lays out its text semibold in both states, as the selected
/// tab shows it. The unselected label is centred over the same box, so
/// switching tabs never shifts their neighbours. Both labels inherit
/// italic and strikethrough.
pub fn label(text: SharedString, selected: bool) -> Div {
    div()
        .relative()
        .flex_shrink_0()
        .whitespace_nowrap()
        .child(
            div()
                .font_weight(FontWeight::SEMIBOLD)
                .when(!selected, |d| d.invisible())
                .child(text.clone()),
        )
        .when(!selected, |d| {
            d.child(
                div()
                    .absolute()
                    .inset_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .font_weight(crate::theme::UI_LABEL_WEIGHT)
                    .child(text),
            )
        })
}
