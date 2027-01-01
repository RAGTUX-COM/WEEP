use super::*;
use crate::assets::icon;
use crate::list::Anchor;
use crate::menu::{ContextMenu, MenuEntry, MenuEvent};

pub(super) struct Field {
    pub(super) label: SharedString,
    pub(super) input: Entity<TextInput>,
    choice: Option<FieldChoice>,
    _subscription: Subscription,
}

struct FieldChoice {
    options: Vec<String>,
    selected: Option<usize>,
    placeholder: SharedString,
    focus: FocusHandle,
    anchor: Anchor,
    menu: Option<Entity<ContextMenu>>,
}

impl ConfirmDialog {
    /// Adds the labelled field holding `text`; Enter in it presses the
    /// focused button, Escape cancels. The caller focuses
    /// [`ConfirmDialog::field_focus`].
    pub fn set_field(
        &mut self,
        label: impl Into<SharedString>,
        text: &str,
        cx: &mut Context<Self>,
    ) {
        let input = cx.new(|cx| {
            let mut input = TextInput::new("", cx);
            input.set_text_at_end(text, cx);
            input
        });
        let subscription =
            cx.subscribe(
                &input,
                |this: &mut Self, _, event: &InputEvent, cx| match event {
                    InputEvent::Submit { .. } => this.choose(this.focused, cx),
                    InputEvent::Cancel => cx.emit(DialogEvent::Cancelled),
                    InputEvent::Changed if this.choice().is_some() => cx.notify(),
                    InputEvent::Changed | InputEvent::Tab { .. } => {}
                },
            );
        self.field = Some(Field {
            label: label.into(),
            input,
            _subscription: subscription,
            choice: None,
        });
        cx.notify();
    }

    /// The field's text ("" without one).
    pub fn field_text(&self, cx: &App) -> String {
        self.field
            .as_ref()
            .map(|field| field.input.read(cx).text().to_string())
            .unwrap_or_default()
    }

    /// The field's focus handle, when there is one.
    pub fn field_focus(&self, cx: &App) -> Option<FocusHandle> {
        self.field
            .as_ref()
            .map(|field| field.input.read(cx).focus_handle(cx))
    }

    /// Paints the field's chars as bullets (a password's field).
    pub fn mask_field(&mut self, cx: &mut Context<Self>) {
        if let Some(field) = &self.field {
            field.input.update(cx, |input, cx| {
                input.masked = true;
                cx.notify();
            });
        }
    }

    fn choice(&self) -> Option<&FieldChoice> {
        self.field.as_ref()?.choice.as_ref()
    }

    fn choice_mut(&mut self) -> Option<&mut FieldChoice> {
        self.field.as_mut()?.choice.as_mut()
    }

    pub(super) fn field_ready(&self, cx: &App) -> bool {
        let Some(field) = &self.field else {
            return true;
        };
        field.choice.is_none()
            || (self.field_choice().is_some() && !field.input.read(cx).text().trim().is_empty())
    }

    pub(super) fn render_field(
        &self,
        theme: &Theme,
        m: &Metrics,
        window: &Window,
        cx: &Context<Self>,
    ) -> Option<gpui::Div> {
        let field = self.field.as_ref()?;
        let focused = field.input.read(cx).is_focused(window)
            || self.choice().is_some_and(|c| c.menu.is_some());
        let border = px(m.control_border);
        let input = div()
            .relative()
            .flex_1()
            .min_w_0()
            .h(px(m.popup_field_height))
            .px(px(m.filter_menu_field_pad_x))
            .flex()
            .items_center()
            .rounded(px(m.input_radius))
            .bg(theme.popup_bg.blend(theme.input_bg))
            .map(|d| crate::theme::with_border(d, border))
            .border_color(theme.input_border)
            .when(focused, |d| {
                d.border_color(theme.input_focus_border).child(focus_ring(
                    border,
                    m.focus_outline,
                    m.input_radius,
                    theme.input_focus_outline,
                ))
            })
            .child(div().flex_1().min_w_0().h_full().child(field.input.clone()));
        Some(
            div()
                .mt(px(m.dialog_title_gap))
                .flex_shrink_0()
                .flex()
                .flex_col()
                .child(
                    wrapped(field.label.clone(), None)
                        .line_height(px(m.dialog_message_line))
                        .font_weight(crate::theme::UI_LABEL_WEIGHT),
                )
                .child(
                    div()
                        .mt(px(m.dialog_field_gap))
                        .flex()
                        .gap(px(m.dialog_choice_gap))
                        .children(self.choice_trigger(theme, m, window, cx))
                        .child(input),
                ),
        )
    }

    pub fn set_field_choices(
        &mut self,
        options: Vec<String>,
        selected: Option<usize>,
        placeholder: impl Into<SharedString>,
        cx: &mut Context<Self>,
    ) {
        let Some(field) = &mut self.field else {
            return;
        };
        field.input.update(cx, |input, _| input.pass_tab = true);
        field.choice = Some(FieldChoice {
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
        let choice = self.choice()?;
        choice.options.get(choice.selected?).map(String::as_str)
    }

    pub(super) fn switch_field_focus(&self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let (Some(choice), Some(field)) = (self.choice(), self.field_focus(cx)) else {
            return false;
        };
        if let Some(menu) = &choice.menu {
            menu.update(cx, |menu, cx| menu.dismiss(window, cx));
        } else if choice.focus.is_focused(window) {
            field.focus(window, cx);
        } else {
            choice.focus.focus(window, cx);
        }
        cx.notify();
        true
    }

    fn show_choices(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let restore = self.field_focus(cx);
        let Some(choice) = self.choice_mut() else {
            return;
        };
        if let Some(menu) = &choice.menu {
            menu.update(cx, |menu, cx| menu.dismiss(window, cx));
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
                        if let Some(choice) = this.choice_mut() {
                            choice.selected = Some(index);
                            cx.notify();
                        }
                    });
                })
            })
            .collect();
        let menu = cx.new(|cx| {
            ContextMenu::new(entries, gpui::Point::default(), restore, cx)
                .with_dropdown(choice.anchor.clone(), choice.selected)
        });
        cx.subscribe(&menu, |this, menu, _: &MenuEvent, cx| {
            if let Some(choice) = this.choice_mut() {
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
        let choice = self.choice()?;
        let label = self.field_choice().unwrap_or(&choice.placeholder);
        let focused = choice.focus.is_focused(window);
        let tui = crate::skin::Skin::current(cx) == crate::skin::Skin::Tui;
        let trigger = if tui {
            tui_button(
                "field-choice",
                label,
                ButtonKind::Secondary,
                focused,
                theme,
                crate::skin::Cell::current(cx),
            )
            .overflow_hidden()
            .text_ellipsis()
        } else {
            dropdown_box(label.to_owned(), choice.menu.is_some(), focused, theme, m)
                .id("field-choice")
                .flex_none()
                .font_weight(crate::theme::UI_LABEL_WEIGHT)
                .h(px(m.popup_field_height))
                .cursor_pointer()
                .hover(|style| style.bg(theme.button_secondary_bg_hovered))
        };
        let dialog = cx.entity();
        let border = if tui { px(0.) } else { px(m.control_border) };
        Some(
            crate::focus_cycle::stop(
                trigger
                    .relative()
                    .max_w(gpui::relative(0.5))
                    .children(
                        choice
                            .menu
                            .clone()
                            .map(|menu| choice.anchor.overlay(menu, border)),
                    )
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
