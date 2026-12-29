use super::*;

pub(crate) fn status_mark(status: Status, theme: &Theme, m: &Metrics) -> gpui::Div {
    let (glyph, color) = status_glyph(status, theme);
    div()
        .flex_shrink_0()
        .flex()
        .justify_center()
        .items_center()
        .text_color(color)
        .map(|d| match status {
            Status::Added if cfg!(target_os = "windows") => {
                d.child(icon("weep/git-plus", m.icon_size, color))
            }
            Status::Deleted if cfg!(target_os = "windows") => {
                d.child(icon("weep/git-minus", m.icon_size, color))
            }
            Status::Modified | Status::Renamed if cfg!(target_os = "windows") => {
                d.child(icon("weep/git-dot", m.icon_size, color))
            }
            Status::Modified | Status::Renamed => {
                d.child(div().size(px(m.git_status_dot)).rounded_full().bg(color))
            }
            _ => d.font_weight(FontWeight::SEMIBOLD).child(glyph),
        })
}

pub(super) fn file_caption(entry: &StatusEntry, theme: &Theme, m: &Metrics) -> gpui::Div {
    let name = entry
        .path
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    let old = entry
        .old_path
        .as_deref()
        .and_then(std::path::Path::file_name);
    div()
        .flex_1()
        .min_w_0()
        .flex()
        .items_center()
        .overflow_hidden()
        .whitespace_nowrap()
        .child(
            status_mark(entry.status, theme, m)
                .ml(px(m.git_status_x - m.icon_size / 2.))
                .w(px(m.icon_size)),
        )
        .child(
            icon(file_icon(&name), m.icon_size, theme.icon_primary)
                .ml(px(m.git_icon_x - m.git_status_x - m.icon_size)),
        )
        .child(
            div()
                .ml(px(m.git_name_x - m.git_icon_x - m.icon_size / 2.))
                .min_w_0()
                .overflow_hidden()
                .text_color(status_text_color(entry.status, theme, Skin::Fleet))
                .child(crate::label::fitted(name)),
        )
        .when(entry.status == Status::Recreated, |d| {
            d.child(
                div()
                    .ml(px(m.git_old_name_gap))
                    .text_color(theme.git_deleted_text)
                    .child("Deletion staged"),
            )
        })
        .children(old.map(|n| {
            div()
                .ml(px(m.git_old_name_gap))
                .min_w_0()
                .overflow_hidden()
                .text_color(theme.text_secondary)
                .line_through()
                .child(crate::label::fitted(format!("({})", n.to_string_lossy())))
        }))
}

// Discarding an untracked file is an explicit context-menu action.
pub(crate) fn show_revert(entry: &StatusEntry) -> bool {
    entry.status != Status::Untracked && entry.revert_blocker().is_none()
}

impl GitTool {
    pub(super) fn row_actions(
        &self,
        ix: usize,
        entry: &StatusEntry,
        compact: bool,
        theme: &Theme,
        m: &Metrics,
        cx: &Context<Self>,
    ) -> gpui::Div {
        let button = |id: &'static str, image, label: &'static str| {
            crate::toolbar::inline_button(
                ElementId::NamedInteger(id.into(), ix as u64),
                image,
                theme,
                m,
            )
            .size(px(m.git_row_action))
            .tooltip(crate::tooltip::Tooltip::text(label))
        };
        let actions = div()
            .flex_shrink_0()
            .flex()
            .items_center()
            .mr(px(m.git_rows_gap));
        if compact {
            let path = entry.path.clone();
            let anchor = crate::list::Anchor::default();
            return actions.child(
                button(
                    "git-file-actions",
                    "expui/general/moreHorizontal",
                    "File Actions",
                )
                .relative()
                .child(anchor.child())
                .on_click(cx.listener(
                    move |_, event: &gpui::ClickEvent, _, cx| {
                        cx.stop_propagation();
                        cx.emit(GitToolEvent::FileMenu {
                            path: path.clone(),
                            at: anchor.menu(event.position()),
                        });
                    },
                )),
            );
        }
        actions
            .when(show_revert(entry), |d| {
                let entry = entry.clone();
                d.child(
                    button("git-revert-file", "expui/general/undo", "Revert File").on_click(
                        cx.listener(move |_, _, _, cx| {
                            cx.stop_propagation();
                            cx.emit(GitToolEvent::Revert(entry.clone()));
                        }),
                    ),
                )
            })
            .when(entry.status != Status::Deleted, |d| {
                let path = entry.path.clone();
                d.child(
                    button("git-edit-file", "expui/general/edit", "Open File (F4)").on_click(
                        cx.listener(move |_, _, _, cx| {
                            cx.stop_propagation();
                            cx.emit(GitToolEvent::OpenFile(path.clone()));
                        }),
                    ),
                )
            })
    }
}
