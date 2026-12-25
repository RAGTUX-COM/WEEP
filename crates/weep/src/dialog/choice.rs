use super::*;
use crate::assets::icon;
use crate::list::Anchor;
use crate::menu::{ContextMenu, MenuEntry, MenuEvent};

pub(super) struct FieldChoice {
    options: Vec<String>,
    selected: Option<usize>,
    placeholder: SharedString,
    focus: FocusHandle,
    anchor: Anchor,
    menu: Option<Entity<ContextMenu>>,
}

impl ConfirmDialog {
    pub fn set_field_choices(
        &mut self,
        options: Vec<String>,
        selected: Option<usize>,
        placeholder: impl Into<SharedString>,
        cx: &mut Context<Self>,
    ) {
        let Some((_, input, _)) = &self.field else {
            return;
        };
        input.update(cx, |input, _| input.pass_tab = true);
        self.choice = Some(FieldChoice {
            selected: selected.filter(|i| *i < options.len()),
            options,
            placeholder: placeholder.into(),
            focus: cx.focus_handle(),
            anchor: Anchor::default(),
            menu: None,
        });
        cx.notify();
    }

    pub fn field_choice(&self) -> Option<&str> {
        let choice = self.choice.as_ref()?;
        choice.options.get(choice.selected?).map(String::as_str)
    }

    pub(super) fn choice_menu(&self) -> Option<Entity<ContextMenu>> {
        self.choice.as_ref()?.menu.clone()
    }

    pub(super) fn switch_field_focus(&self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let (Some(choice), Some(field)) = (&self.choice, self.field_focus(cx)) else {
            return false;
        };
        if choice.focus.is_focused(window) {
            field.focus(window, cx);
        } else {
            choice.focus.focus(window, cx);
        }
        cx.notify();
        true
    }

    fn show_choices(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let restore = self.field_focus(cx);
        let Some(choice) = &mut self.choice else {
            return;
        };
        if choice.menu.is_some() {
            return;
        }
        let entries = choice
            .options
            .iter()
            .enumerate()
            .map(|(index, name)| {
                let dialog = cx.weak_entity();
                MenuEntry::custom(name.clone(), move |_, cx| {
                    let _ = dialog.update(cx, |this, cx| {
                        if let Some(choice) = &mut this.choice {
                            choice.selected = Some(index);
                            cx.notify();
                        }
                    });
                })
            })
            .collect();
        let mut at = choice.anchor.at(point(px(0.), px(0.)));
        at.y += px(cx.global::<Metrics>().filter_menu_top_gap);
        let menu =
            cx.new(|cx| ContextMenu::new(entries, at, restore, cx).with_selection(choice.selected));
        cx.subscribe(&menu, |this, menu, _: &MenuEvent, cx| {
            if let Some(choice) = &mut this.choice {
                if choice.menu.as_ref() == Some(&menu) {
                    choice.menu = None;
                    cx.notify();
                }
            }
        })
        .detach();
        menu.read(cx).focus_handle(cx).focus(window, cx);
        choice.menu = Some(menu);
        cx.notify();
    }

    pub(super) fn choice_trigger(
        &self,
        theme: &Theme,
        m: &Metrics,
        window: &Window,
        cx: &Context<Self>,
    ) -> Option<gpui::AnyElement> {
        let choice = self.choice.as_ref()?;
        let label = self.field_choice().unwrap_or(&choice.placeholder);
        let focused = choice.focus.is_focused(window);
        let trigger = if crate::skin::Skin::current(cx) == crate::skin::Skin::Tui {
            tui_button(
                "field-choice",
                label,
                ButtonKind::Secondary,
                focused,
                theme,
                crate::skin::Cell::current(cx),
            )
        } else {
            dropdown_box(label.to_owned(), choice.menu.is_some(), focused, theme, m)
                .id("field-choice")
                .flex_none()
                .h(px(m.popup_field_height))
                .cursor_pointer()
                .hover(|style| style.bg(theme.button_secondary_bg_hovered))
        };
        let dialog = cx.entity();
        Some(
            crate::focus_cycle::stop(
                trigger
                    .relative()
                    .max_w(gpui::relative(0.5))
                    .child(choice.anchor.child())
                    .on_click(cx.listener(|this, _, window, cx| this.show_choices(window, cx)))
                    .on_action(
                        cx.listener(|this, _: &crate::actions::PopupDown, window, cx| {
                            this.show_choices(window, cx)
                        }),
                    )
                    .on_action(cx.listener(|this, _: &PopupConfirm, window, cx| {
                        this.show_choices(window, cx)
                    })),
                &choice.focus,
                move |window, cx| dialog.update(cx, |this, cx| this.show_choices(window, cx)),
            )
            .into_any_element(),
        )
    }
}

/// A dropdown's box: `text` cut with an ellipsis
/// `SETTINGS_DROPDOWN_PAD_X` in from its border, the chevron (up while
/// `open`) 12 before its end, `dropdown.*` colours, and while `focused`
/// Fleet's ring: the border in `dropdown.focusBorder` and 2 px of
/// `dropdown.focusOutline` outside it (lane D).
pub(crate) fn dropdown_box(
    text: impl IntoElement,
    open: bool,
    focused: bool,
    theme: &Theme,
    m: &Metrics,
) -> gpui::Div {
    div()
        .flex_1()
        .min_w_0()
        .relative()
        .h(px(m.settings_control_height))
        .pl(px(m.settings_dropdown_pad_x))
        .pr(px(m.settings_chevron_right))
        .flex()
        .items_center()
        .rounded(px(m.button_radius))
        .map(|d| crate::theme::with_border(d, px(m.control_border)))
        .border_color(if focused {
            theme.dropdown_focus_border
        } else {
            theme.dropdown_border
        })
        .bg(theme.dropdown_bg)
        .text_color(theme.dropdown_text)
        .child(
            div()
                .flex_1()
                .min_w_0()
                .overflow_hidden()
                .whitespace_nowrap()
                .text_ellipsis()
                .child(text),
        )
        .child(
            div()
                .size(px(m.settings_chevron_box))
                .flex_shrink_0()
                .flex()
                .items_center()
                .justify_center()
                .child(icon(
                    if open {
                        "expui/general/chevronUp"
                    } else {
                        "expui/general/chevronDown"
                    },
                    m.settings_chevron_box,
                    theme.icon_primary,
                )),
        )
        .when(focused, |d| {
            d.child(focus_ring(
                px(m.control_border),
                m.focus_outline,
                m.button_radius,
                theme.dropdown_focus_outline,
            ))
        })
}
