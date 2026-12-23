//! One square for binary controls and partial selections. The caller owns
//! the click target: in Settings it also includes the label.

use crate::assets::icon;
use crate::theme::{with_border, Metrics, Theme};
use gpui::{div, prelude::*, px, Div, ElementId, Stateful};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CheckState {
    Off,
    Some,
    All,
}

impl From<bool> for CheckState {
    fn from(on: bool) -> Self {
        if on {
            Self::All
        } else {
            Self::Off
        }
    }
}

pub(crate) fn checkbox(
    id: impl Into<ElementId>,
    state: CheckState,
    theme: &Theme,
    m: &Metrics,
) -> Stateful<Div> {
    square(state, true, theme, m).id(id).cursor_pointer()
}

pub(crate) fn square(state: CheckState, enabled: bool, theme: &Theme, m: &Metrics) -> Div {
    let square = div()
        .size(px(m.checkbox))
        .flex_shrink_0()
        .rounded(px(m.checkbox_radius))
        .flex()
        .items_center()
        .justify_center();
    if state == CheckState::Off {
        let square = with_border(square, px(m.control_border));
        if !enabled {
            return square.border_color(theme.checkbox_off_border_disabled);
        }
        let bg = theme.checkbox_off_bg_hovered;
        let border = theme.checkbox_off_border_hovered;
        return square
            .bg(theme.checkbox_off_bg)
            .border_color(theme.checkbox_off_border)
            .hover(move |d| d.bg(bg).border_color(border));
    }
    let (square, ink) = if enabled {
        let bg = theme.checkbox_on_bg_hovered;
        (
            square.bg(theme.checkbox_on_bg).hover(move |d| d.bg(bg)),
            theme.checkbox_icon,
        )
    } else {
        (
            square.bg(theme.checkbox_on_bg_disabled),
            theme.checkbox_icon_disabled,
        )
    };
    if state == CheckState::Some {
        square.child(
            div()
                .w(px(m.checkbox_dash))
                .h(px(2. * m.zoom))
                .rounded_full()
                .bg(ink),
        )
    } else {
        square.child(icon("weep/check", m.checkbox - 2. * m.zoom, ink))
    }
}
