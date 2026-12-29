use super::*;
use crate::dialog::{button_frame, ButtonKind};
use crate::diff_view::DiffSource;
use crate::skin::{self, Cell, Skin};
use gpui::AnyElement;

const MESSAGE: &str = "File has been changed on disk";

#[derive(Clone, Copy)]
enum Change {
    Compare,
    Overwrite,
    Reload,
}

impl Change {
    const ACTIONS: [Self; 3] = [Self::Compare, Self::Overwrite, Self::Reload];

    fn label(self) -> &'static str {
        match self {
            Self::Compare => "Compare",
            Self::Overwrite => "Overwrite",
            Self::Reload => "Reload",
        }
    }

    fn kind(self) -> ButtonKind {
        match self {
            Self::Compare => ButtonKind::Primary,
            Self::Overwrite | Self::Reload => ButtonKind::Secondary,
        }
    }

    fn detail(self) -> &'static str {
        match self {
            Self::Compare => "Compare the file on disk with your edits",
            Self::Overwrite => "Replace the file on disk with your edits",
            Self::Reload => "Discard your edits and load the file from disk",
        }
    }
}

impl Workspace {
    pub(super) fn review_disk_change(
        &mut self,
        editor: Entity<EditorView>,
        cx: &mut Context<Self>,
    ) {
        let doc = editor.read(cx).document.read(cx);
        let name = doc.title();
        let generation = doc.disk_generation;
        let mut buttons = Change::ACTIONS
            .map(|change| DialogButton {
                label: change.label().into(),
                kind: change.kind(),
            })
            .to_vec();
        buttons.push(DialogButton::secondary("Cancel"));
        self.confirm(
            format!("{name} has changed on disk"),
            Some(
                "Overwrite replaces the file on disk with your edits. Reload discards your edits."
                    .into(),
            ),
            buttons,
            cx,
            move |this, ix, cx| {
                if let Some(&choice) = Change::ACTIONS.get(ix) {
                    this.resolve_disk_change(&editor, choice, generation, cx);
                }
            },
        );
    }

    fn resolve_disk_change(
        &mut self,
        editor: &Entity<EditorView>,
        change: Change,
        generation: u64,
        cx: &mut Context<Self>,
    ) {
        let document = editor.read(cx).document.clone();
        let doc = document.read(cx);
        if !doc.conflict {
            return;
        }
        let Some(path) = doc.path.clone() else { return };
        match change {
            Change::Compare => {
                let Some(old) = self.comparison_text(&path, cx) else {
                    return;
                };
                let doc = document.read(cx);
                let title = format!("{} (disk vs unsaved snapshot)", doc.title());
                let source = DiffSource::texts(title.clone(), Some(path), old, doc.buffer.text());
                self.begin_revision(cx);
                let view = cx.new(|cx| DiffView::custom(title, vec![source], cx));
                self.open_diff_tab(view, cx);
            }
            Change::Overwrite => {
                if doc.disk_generation != generation || doc.disk_changed() {
                    self.notify_disk_change(&document, "File changed again", cx);
                    return;
                }
                self.unwritten.save_asked(document.entity_id());
                if let Err(e) = editor.update(cx, |e, cx| e.save(cx)) {
                    self.file_error("save", &path, e.to_string(), cx);
                }
            }
            Change::Reload => {
                if let Err(e) = document.update(cx, |d, cx| d.reload_from_disk(cx)) {
                    self.file_error("reload", &path, e.to_string(), cx);
                }
            }
        }
        cx.notify();
    }

    pub(super) fn notify_disk_change(
        &mut self,
        document: &Entity<Document>,
        title: &'static str,
        cx: &mut Context<Self>,
    ) {
        let doc = document.read(cx);
        let Some(path) = doc.path.as_ref() else {
            return;
        };
        let name = crate::debug_tool::relative_path(path, &self.root);
        let message = format!("{name} changed on disk.");
        if !doc.conflict {
            self.notify_error(title, message, cx);
            return;
        }
        let workspace = cx.weak_entity();
        let id = document.entity_id();
        let generation = doc.disk_generation;
        let compare: crate::notifications::LinkFn = std::rc::Rc::new(move |_, cx| {
            let _ = workspace.update(cx, |this, cx| {
                let Some(editor) = this.editor_of(id, cx) else {
                    return;
                };
                this.resolve_disk_change(&editor, Change::Compare, generation, cx);
            });
        });
        self.notifications.update(cx, |n, cx| {
            n.push_linked(
                Level::Error,
                title,
                Some(message),
                ("Compare".into(), compare),
                cx,
            )
        });
        cx.notify();
    }

    pub(super) fn with_conflict_banner(
        &self,
        body: Div,
        editor: &Entity<EditorView>,
        theme: &Theme,
        m: &Metrics,
        cx: &Context<Self>,
    ) -> Div {
        let generation = editor.read(cx).document.read(cx).disk_generation;
        let activate = |change: Change| {
            let editor = editor.clone();
            cx.listener(move |this, _, _, cx| {
                this.resolve_disk_change(&editor, change, generation, cx)
            })
        };
        if Skin::current(cx) == Skin::Tui {
            let cell = Cell::current(cx);
            let overwrite = skin::button("banner-overwrite", "Overwrite", true, theme, cell)
                .on_click(activate(Change::Overwrite));
            let reload = skin::button("banner-reload", "Reload", true, theme, cell)
                .on_click(activate(Change::Reload));
            return body.child(banner_tui(overwrite, reload, theme, m, cell));
        }
        let handlers = Change::ACTIONS.map(activate);
        let editor = editor.clone();
        let review = cx.listener(move |this, _, _, cx| this.review_disk_change(editor.clone(), cx));
        let theme = theme.clone();
        let m = *m;
        div()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .child(gpui::container_query(move |size, window, _| {
                let width = f32::from(size.width);
                let short = f32::from(size.height)
                    < m.banner_height + 2. * m.banner_top + m.editor_line_height;
                let button_width = |text: &str| {
                    let text = crate::editor::problems::text_width(
                        text,
                        crate::theme::UI_LABEL_WEIGHT,
                        window.rem_size().into(),
                        &theme,
                        window,
                    );
                    f32::from(text).ceil() + m.banner_button_pad_x * 2.
                };
                let full = m.banner_pad_left
                    + m.banner_pad_right
                    + 2.
                    + m.banner_gap
                    + theme.ui_text_width(MESSAGE, window).ceil()
                    + 2. * m.banner_button_gap
                    + Change::ACTIONS
                        .iter()
                        .map(|action| button_width(action.label()))
                        .sum::<f32>();
                let button = |id: ElementId, kind| {
                    button_frame(id, kind, false, &theme, &m)
                        .h(px(m.banner_button_height))
                        .px(px(m.banner_button_pad_x - m.control_border))
                        .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
                };
                let banner = if width >= full + 2. * m.banner_top && !short {
                    let buttons = Change::ACTIONS.into_iter().zip(handlers).enumerate().map(
                        |(i, (action, handle))| {
                            let id = ElementId::NamedInteger("disk-change".into(), i as u64);
                            button(id, action.kind())
                                .tooltip(Tooltip::text(action.detail()))
                                .on_click(handle)
                                .child(action.label())
                        },
                    );
                    div()
                        .flex()
                        .items_center()
                        .h(px(m.banner_height))
                        .pl(px(m.banner_pad_left))
                        .pr(px(m.banner_pad_right))
                        .gap(px(m.banner_gap))
                        .rounded(px(m.popup_radius))
                        .border_1()
                        .border_color(theme.popup_border)
                        .bg(theme.popup_bg)
                        .text_color(theme.text_primary)
                        .whitespace_nowrap()
                        .child(MESSAGE)
                        .child(div().flex().gap(px(m.banner_button_gap)).children(buttons))
                        .into_any_element()
                } else {
                    let label = ["File changed on disk…", "Review…"]
                        .into_iter()
                        .find(|label| {
                            button_width(label)
                                + m.icon_size
                                + m.button_icon_gap
                                + 2. * m.banner_top
                                <= width
                        });
                    button("disk-review".into(), ButtonKind::Secondary)
                        .tooltip(Tooltip::text("Review changes on disk"))
                        .gap(px(m.button_icon_gap))
                        .on_click(review)
                        .when(label.is_none(), |d| d.w(px(m.banner_button_height)).px_0())
                        .child(icon("expui/status/warning", m.icon_size, theme.warning))
                        .children(label)
                        .into_any_element()
                };
                div()
                    .size_full()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .w_full()
                            .flex_shrink_0()
                            .flex()
                            .items_center()
                            .justify_center()
                            .when(!short, |d| d.py(px(m.banner_top)))
                            .map(|d| theme.ui_text(d))
                            .child(banner),
                    )
                    .child(body)
            }))
    }
}

fn banner_tui(
    overwrite: Stateful<Div>,
    reload: Stateful<Div>,
    theme: &Theme,
    m: &Metrics,
    cell: Cell,
) -> AnyElement {
    let cols = 2 + 1 + MESSAGE.len() + 2 + "[ Overwrite ]".len() + 1 + "[ Reload ]".len() + 1;
    let body = div()
        .size_full()
        .px(px(cell.w))
        .flex()
        .whitespace_nowrap()
        .text_color(theme.text_primary)
        .child(div().flex_1().child(MESSAGE))
        .child(overwrite)
        .child(div().w(px(cell.w)))
        .child(reload)
        .into_any_element();
    div()
        .absolute()
        .top(px(cell.h))
        .left_0()
        .right_0()
        .flex()
        .justify_center()
        .child(
            skin::boxed(
                cell,
                cols,
                3,
                Vec::new(),
                Vec::new(),
                body,
                theme.popup_bg,
                theme.warning,
                theme,
                *m,
            )
            .occlude(),
        )
        .into_any_element()
}
