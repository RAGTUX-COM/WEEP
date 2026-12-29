use super::*;
use crate::debug_tool::section_title;

fn import_detail(error: &ImportError) -> SharedString {
    let Some((path, detail)) = error.display.split_once(": ") else {
        return error.display.clone();
    };
    if Path::new(path) == Path::new(&error.manifest) {
        detail.to_owned().into()
    } else {
        error.display.clone()
    }
}

fn import_summary(status: &BuildStatus, projects: usize, errors: &[ImportError]) -> &'static str {
    match status {
        BuildStatus::NoManifest => "No supported build manifest found",
        BuildStatus::Loading => "Importing projects…",
        BuildStatus::Failed(_) if errors.iter().any(|e| e.retained) => {
            "Could not reload all projects"
        }
        BuildStatus::Failed(_) if projects > 0 => "Some projects failed to import",
        BuildStatus::Failed(_) => "Project import failed",
        BuildStatus::Ready => "Project import complete",
    }
}

impl Workspace {
    pub(in crate::workspace) fn build_output(
        &self,
        theme: &Theme,
        m: &Metrics,
        cx: &Context<Self>,
    ) -> gpui::AnyElement {
        let cargo = &self.cargo;
        let model = &cargo.model;
        let loading = model.status == BuildStatus::Loading;
        let changed = cargo.waits || cargo.stale;
        let summary = import_summary(&model.status, model.projects.len(), &cargo.errors);
        let (mark, color) = match model.status {
            BuildStatus::Failed(_) => ("expui/status/error", theme.icon_red),
            BuildStatus::Ready if changed => ("expui/status/warning", theme.icon_yellow),
            BuildStatus::Ready => ("expui/status/success", theme.icon_green),
            _ => ("expui/status/info", theme.icon_blue),
        };
        let row = || {
            div()
                .flex()
                .items_center()
                .flex_shrink_0()
                .min_w_0()
                .gap(px(m.breakpoints_count_gap))
                .py(px(m.tree_row_inset))
        };
        let line = |text: SharedString| div().min_w_0().flex_1().child(text);
        let notice = |text: SharedString| {
            div()
                .flex_shrink_0()
                .py(px(m.tree_row_inset))
                .text_color(theme.text_secondary)
                .child(text)
        };
        let header = row()
            .h(px(m.breakpoints_header))
            .mt(px(m.breakpoints_top))
            .child(
                div()
                    .min_w_0()
                    .flex_1()
                    .overflow_hidden()
                    .child(section_title("Project import", theme)),
            )
            .when(!loading && self.present.has(Rung::BuildTool), |d| {
                d.child(
                    toolbar::icon_button("build-reload", "expui/general/refresh", theme, m)
                        .size(px(m.run_tool_button))
                        .tooltip(Tooltip::text("Reload Projects"))
                        .on_click(|_, window, cx| {
                            window.dispatch_action(Box::new(CargoRefresh), cx)
                        }),
                )
            });
        let pad = px(m.panel_pad_x + m.debug_section_pad_x);
        let mut body = div()
            .id("build-output")
            .flex_1()
            .min_h_0()
            .px(pad)
            .overflow_y_scroll()
            .track_scroll(&cargo.output_scroll)
            .flex()
            .flex_col()
            .whitespace_normal()
            .child(
                row()
                    .child(icon(mark, m.icon_size, color))
                    .child(line(summary.into())),
            );
        if model.status == BuildStatus::NoManifest {
            if let Some(words) = &model.words {
                body = body.child(notice(words.empty.to_string().into()));
            }
        }
        if changed {
            body = body.child(notice(
                "Build files changed. Reloading may run scripts. Only reload projects you trust."
                    .into(),
            ));
        }
        for (ix, error) in cargo.errors.iter().enumerate() {
            let message = error.message.clone();
            let copy = toolbar::icon_button(("build-copy", ix), "expui/general/copy", theme, m)
                .size(px(m.run_tool_button))
                .tooltip(Tooltip::text("Copy Error"))
                .on_click(move |_, _, cx| {
                    cx.write_to_clipboard(gpui::ClipboardItem::new_string(message.to_string()))
                });
            let mut title = error.manifest.clone();
            if error.retained {
                title.push_str(" · Using previous import");
            }
            body = body
                .child(
                    row()
                        .child(line(title.into()).text_color(theme.text_dangerous))
                        .child(copy),
                )
                .child(
                    div()
                        .flex_shrink_0()
                        .font(gpui::font(theme.mono_font.clone()))
                        .child(import_detail(error)),
                );
        }
        if !loading {
            for project in &model.projects {
                let title = if project.title == "." {
                    self.shown_workspace_name(cx)
                } else {
                    project.title.clone()
                };
                body = body.child(
                    row()
                        .child(icon(&project.words.icon, m.icon_size, theme.icon_primary))
                        .child(line(format!("{title} · {}", project.words.name).into())),
                );
            }
            body = body.children(model.notes.iter().map(|note| notice(note.clone().into())));
        }
        if let Some((id, view)) = self
            .runs
            .iter()
            .filter(|(_, view)| view.read(cx).compiler_messages().is_some())
            .max_by_key(|(_, view)| view.read(cx).started())
        {
            let id = *id;
            let run = view.read(cx);
            let started = run.started();
            let title = format!("Show in Run · {}", run.name());
            body = body.child(
                row()
                    .id("build-run")
                    .cursor_pointer()
                    .text_color(theme.link)
                    .hover(|s| s.underline())
                    .when(run.failed(cx), |d| {
                        d.child(icon("expui/status/error", m.icon_size, theme.icon_red))
                            .tooltip(Tooltip::text("Run failed"))
                    })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if this
                            .run_view(id)
                            .is_some_and(|v| v.read(cx).started() == started)
                        {
                            this.show_run_tab(id, cx);
                        }
                    }))
                    .child(line(title.into())),
            );
        }
        let toolchains = self.toolchain_rows(cx);
        if !toolchains.is_empty() {
            body = body
                .child(section_title("Toolchains", theme).mt(px(m.panel_pad_x)))
                .children(toolchains.into_iter().map(|tool| notice(tool.label)));
        }
        if !self.smart.enabled {
            body = body.child(notice("Smart Mode is off".into()));
        }
        div()
            .size_full()
            .flex()
            .flex_col()
            .overflow_hidden()
            .child(header.px(pad))
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .child(body)
                    .child(crate::scrollbar::top_fade(&cargo.output_scroll, theme, m))
                    .child(crate::scrollbar::scrollbar(
                        "build-scroll",
                        &cargo.output_scroll,
                        m.scrollbar_thumb,
                        theme,
                        m,
                    )),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn import_detail_omits_only_the_repeated_path_above_it() {
        let root = Path::new("/w");
        let manifest = root.join("web/package.json");
        for (text, detail) in [
            ("web/package.json: not JSON", "not JSON"),
            (
                "web/package.json:2:5: invalid",
                "web/package.json:2:5: invalid",
            ),
            ("web/other.json: bad key", "web/other.json: bad key"),
            ("error: missing field", "error: missing field"),
        ] {
            let error = ImportError::new(root, &manifest, text.into(), false);
            assert_eq!(import_detail(&error).as_ref(), detail);
            assert_eq!(error.message.as_ref(), text);
        }
    }

    #[test]
    fn a_failed_reload_is_distinct_from_a_partial_first_import() {
        let status = BuildStatus::Failed("invalid manifest".into());
        let mut errors = [ImportError::new(
            Path::new("/w"),
            Path::new("/w/api/Cargo.toml"),
            "invalid manifest".into(),
            false,
        )];
        assert_eq!(import_summary(&status, 0, &errors), "Project import failed");
        assert_eq!(
            import_summary(&status, 1, &errors),
            "Some projects failed to import"
        );
        errors[0].retained = true;
        assert_eq!(
            import_summary(&status, 1, &errors),
            "Could not reload all projects"
        );
    }
}
