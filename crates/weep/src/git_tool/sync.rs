use super::*;

fn branch_chip(m: &Metrics, window: &Window) -> gpui::Div {
    div()
        .h(px(m.git_chip_height))
        .px(px(m.git_chip_pad_x))
        .flex()
        .items_center()
        .rounded(px(m.button_radius))
        .border(px(m.control_border))
        .when(cfg!(target_os = "windows"), |chip| {
            use crate::theme::{center_remainder, device_line, metrics::CONTROL_BORDER};
            let edge = (m.control_border - f32::from(device_line(window, CONTROL_BORDER))).max(0.);
            let pad = center_remainder(
                m.git_chip_height - edge,
                m.button_height,
                window.scale_factor(),
            );
            chip.line_height(px(m.button_height)).pb(px(edge + pad))
        })
}

impl SyncState {
    pub(super) fn visible(&self, lane: Lane) -> &[Commit] {
        match lane {
            Lane::Outgoing if !self.closed_local => &self.outgoing,
            Lane::Incoming if self.open_remote && self.publish.is_none() => &self.incoming,
            _ => &[],
        }
    }

    pub(super) fn row(&self, lane: Lane, ix: usize) -> usize {
        if lane == Lane::Incoming {
            2 + self.visible(Lane::Outgoing).len() + ix
        } else {
            1 + ix
        }
    }
}

fn push_subject(count: usize) -> String {
    match count {
        0 => "the current branch".into(),
        1 => "1 commit".into(),
        n => format!("{n} commits"),
    }
}

impl GitTool {
    fn sync_label(&self) -> crate::label::Fitted {
        let ahead = self.sync.outgoing.len().max(self.unsynced);
        let counts = match &self.upstream {
            Some(_) => format!(
                "↑{ahead} ↓{}",
                self.sync.incoming.len().max(self.sync.behind)
            ),
            None => format!("↑{ahead}"),
        };
        fitted(format!("Unsynced commits {counts}")).compact(Some(format!("Sync {counts}").into()))
    }

    pub(super) fn sync_toggle(
        &self,
        theme: &Theme,
        m: &Metrics,
        window: &Window,
        cx: &Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let stop = &self.stops.sync_toggle;
        let (target, arrow, hint) = if self.sections == Sections::Changes {
            (
                Sections::Commits,
                "expui/general/chevronRight",
                "Show unsynced commits",
            )
        } else {
            (
                Sections::Changes,
                "expui/general/chevronDown",
                "Show changed files",
            )
        };
        let switch = move |this: &mut Self, window: &mut Window, cx: &mut Context<Self>| {
            this.sections = target;
            this.stops.sync_toggle.focus(window, cx);
            cx.notify();
        };
        let entity = cx.entity();
        let toggle = div()
            .id("git-sync-toggle")
            .flex_shrink_0()
            .mx(px(m.panel_pad_x))
            .h(px(m.git_header_height))
            .flex()
            .items_center()
            .gap(px(m.history_chip_gap))
            .rounded(px(m.popup_row_radius))
            .cursor_pointer()
            .hover(|s| s.bg(theme.list_bg_hovered))
            .tooltip(crate::tooltip::Tooltip::text(hint))
            .on_click(cx.listener(move |this, _, window, cx| switch(this, window, cx)))
            .child(icon(arrow, m.icon_size, theme.icon_primary))
            .child(
                div()
                    .min_w_0()
                    .overflow_hidden()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme.text_primary)
                    .child(self.sync_label()),
            );
        focus_cycle::ring(
            focus_cycle::stop(toggle, stop, move |window, cx| {
                entity.update(cx, |this, cx| switch(this, window, cx))
            }),
            stop.is_focused(window),
            m.popup_row_radius,
            theme,
            m,
        )
    }

    fn publish_title(&self, theme: &Theme, m: &Metrics) -> gpui::Div {
        let (top, height) = if self.sync.publish.is_some() {
            (m.git_sync_gap + m.git_publish_gap, m.git_publish_line)
        } else {
            (m.git_unsynced_top, m.git_header_height)
        };
        div()
            .flex_shrink_0()
            .mt(px(top))
            .h(px(height))
            .flex()
            .items_center()
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(theme.text_primary)
            .child(div().min_w_0().overflow_hidden().child(self.sync_label()))
    }

    fn push_label(&self, theme: &Theme) -> crate::label::Fitted {
        let action = format!("Push {}", push_subject(self.unsynced));
        let accent = gpui::HighlightStyle {
            color: Some(theme.link),
            ..Default::default()
        };
        fitted(format!("{action} to a new remote branch"))
            .highlights([(0..action.len(), accent)])
            .compact(Some(action.into()))
    }

    fn publish_header(
        &self,
        branch: &weep_git::BranchRow,
        theme: &Theme,
        m: &Metrics,
        window: &Window,
        cx: &Context<Self>,
    ) -> gpui::Div {
        let select = "Select a remote branch";
        let push = format!("push {}", push_subject(self.unsynced));
        let start = select.len() + " or ".len();
        let ranges = [0..select.len(), start..start + push.len()];
        let actions = [
            (
                &self.stops.remote,
                GitToolEvent::SelectUpstream(branch.name.clone()),
            ),
            (&self.stops.push, GitToolEvent::Publish(branch.clone())),
        ];
        let highlights = ranges
            .iter()
            .cloned()
            .zip(&actions)
            .map(|(range, (stop, _))| {
                let style = gpui::HighlightStyle {
                    color: Some(theme.link),
                    underline: stop.is_focused(window).then_some(gpui::UnderlineStyle {
                        thickness: px(m.zoom),
                        color: Some(theme.link),
                        wavy: false,
                    }),
                    ..Default::default()
                };
                (range, style)
            });
        let text = gpui::StyledText::new(format!("{select} or {push} to a new remote branch"))
            .with_highlights(highlights);
        let mut card = div()
            .relative()
            .min_w_0()
            .mt(px(m.git_publish_gap))
            .p(px(m.git_publish_pad))
            .rounded(px(m.git_publish_radius))
            .bg(theme.button_secondary_bg)
            .line_height(px(m.git_publish_line));
        for (stop, event) in &actions {
            let entity = cx.entity();
            let event = event.clone();
            card = card.child(focus_cycle::stop(div().absolute(), stop, move |_, cx| {
                entity.update(cx, |_, cx| cx.emit(event.clone()))
            }));
        }
        let events = actions.map(|(_, event)| event);
        let entity = cx.entity();
        let links = gpui::InteractiveText::new("git-publish", text)
            .on_click(ranges.to_vec(), move |ix, _, cx| {
                entity.update(cx, |_, cx| cx.emit(events[ix].clone()))
            });
        div()
            .flex_shrink_0()
            .min_w_0()
            .px(px(m.panel_pad_x + m.git_publish_inset))
            .text_color(theme.text_primary)
            .child(self.publish_title(theme, m))
            .child(card.child(links))
    }

    pub(super) fn render_publish(
        &self,
        theme: &Theme,
        m: &Metrics,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let commits = commit_rows(self, Lane::Local, self.commits.iter(), theme, m, window, cx);
        let branch: SharedString = self.branch.clone().unwrap_or_default().into();
        let st = &self.stops;
        let chip_focused = st.chip.is_focused(window);
        let chip_at = st.chip_at.clone();
        let push_entity = cx.entity();
        let chip_entity = cx.entity();
        let push_press = cx.entity();
        let chip_press = cx.entity();
        let label = self.push_label(theme);
        git_section("git-commits-section", 0.)
            .when(self.sections == Sections::All, |section| {
                section.child(
                    self.publish_title(theme, m)
                        .px(px(m.panel_pad_x + m.git_publish_inset)),
                )
            })
            .child(
                div()
                    .flex_shrink_0()
                    .mt(px(m.git_push_gap))
                    .mx(px(m.panel_pad_x + m.git_publish_inset))
                    .flex()
                    .child(focus_cycle::stop(
                        crate::dialog::button_frame(
                            "git-push",
                            crate::dialog::ButtonKind::Secondary,
                            st.push.is_focused(window),
                            theme,
                            m,
                        )
                        .h(px(m.git_push_height))
                        .px(px(m.text_button_pad_x))
                        .max_w_full()
                        .text_color(theme.text_primary)
                        .tooltip(crate::tooltip::Tooltip::text(label.text().clone()))
                        .child(div().min_w_0().overflow_hidden().child(label))
                        .active(move |s| s.bg(theme.button_secondary_bg_pressed))
                        .on_click(move |_, _, cx| {
                            push_entity.update(cx, |_, cx| cx.emit(GitToolEvent::Push))
                        }),
                        &st.push,
                        move |_, cx| push_press.update(cx, |_, cx| cx.emit(GitToolEvent::Push)),
                    )),
            )
            .child(
                div()
                    .flex_shrink_0()
                    .mt(px(m.git_chip_gap))
                    .ml(px(m.panel_pad_x + m.git_chip_x))
                    .mr(px(m.panel_pad_x))
                    .flex()
                    .child(focus_cycle::ring(
                        focus_cycle::stop(
                            branch_chip(m, window)
                                .id("git-branch-chip")
                                .child(focus_cycle::bounds(chip_at))
                                .gap(px(m.git_chip_pad_x / 4.))
                                .border_color(theme.git_branch_tag_border)
                                .text_color(theme.git_branch_tag_text)
                                .cursor_pointer()
                                .on_click(move |event, _, cx| {
                                    let at = event.position();
                                    chip_entity
                                        .update(cx, |_, cx| cx.emit(GitToolEvent::Branches(at)));
                                })
                                .min_w_0()
                                .max_w_full()
                                .child(
                                    div()
                                        .min_w_0()
                                        .overflow_hidden()
                                        .child(crate::label::fitted(branch).middle()),
                                )
                                .child(icon(
                                    "expui/general/chevronDown",
                                    m.icon_size * 0.75,
                                    theme.git_branch_tag_text,
                                )),
                            &st.chip,
                            move |_, cx| chip_press.update(cx, |this, cx| this.press_chip(cx)),
                        ),
                        chip_focused,
                        m.button_radius,
                        theme,
                        m,
                    )),
            )
            .child(
                git_list(
                    crate::list::keys(
                        div()
                            .id("git-commits")
                            .key_context(crate::list::context("GitCommits"))
                            .track_focus(&self.local_cursor.focus)
                            .children(commits),
                        cx,
                    ),
                    "git-commits-bar",
                    &self.commits_scroll,
                    theme,
                    m,
                )
                .mt(px(m.git_commits_gap))
                .min_h(px(m.history_commit_height)),
            )
    }

    /// "Unsynced commits" with an upstream, Fleet's form (tool-02): the
    /// header with "↑a ↓b" and "Pull & Push"; a row for the local branch's
    /// chip with its count and Push (disabled with nothing to push), its
    /// commits under it while open; a row for the upstream's chip with
    /// Pull, its commits under it while open.
    pub(super) fn render_sync(
        &self,
        theme: &Theme,
        m: &Metrics,
        layout: &Layout,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let entity = cx.entity();
        let st = &self.stops;
        let ahead = self.sync.outgoing.len().max(self.unsynced);
        let behind = self.sync.incoming.len().max(self.sync.behind);
        let row_margin = |height| {
            if cfg!(target_os = "windows") {
                crate::theme::center_remainder(m.git_sync_row, height, window.scale_factor())
            } else {
                0.
            }
        };
        let button = |id: &'static str,
                      label: &'static str,
                      stop: &FocusHandle,
                      event: GitToolEvent,
                      enabled: bool| {
            let press = entity.clone();
            let click = entity.clone();
            let key = event.clone();
            if enabled {
                crate::dialog::button(
                    id,
                    label.into(),
                    crate::dialog::ButtonKind::Secondary,
                    stop.is_focused(window),
                    theme,
                    m,
                )
            } else {
                crate::dialog::disabled_button(id, label.into(), theme, m)
            }
            .flex_shrink_0()
            .on_click(move |_, _, cx| {
                cx.stop_propagation();
                if enabled {
                    click.update(cx, |_, cx| cx.emit(event.clone()));
                }
            })
            .when(enabled, |button| {
                focus_cycle::stop(button, stop, move |_, cx| {
                    press.update(cx, |_, cx| cx.emit(key.clone()))
                })
            })
        };
        let pull_push = || {
            button(
                "git-pull-push",
                "Pull & Push",
                &st.pull_push,
                self.pull_event(true),
                true,
            )
            .px(px(m.text_button_pad_x))
        };
        let header = if layout.stack_sync || self.sections == Sections::Commits {
            let controls = div()
                .mt(px(m.git_sync_gap))
                .flex()
                .flex_wrap()
                .gap(px(m.history_chip_gap));
            let controls = if let Some(branch) = &self.sync.publish {
                controls
                    .child(
                        button(
                            "git-select-remote",
                            "Remote…",
                            &st.remote,
                            GitToolEvent::SelectUpstream(branch.name.clone()),
                            true,
                        )
                        .px(px(m.git_rows_gap))
                        .tooltip(crate::tooltip::Tooltip::text("Select a remote branch")),
                    )
                    .child(
                        button(
                            "git-publish",
                            "Push",
                            &st.push,
                            GitToolEvent::Publish(branch.clone()),
                            true,
                        )
                        .px(px(m.git_rows_gap))
                        .tooltip(crate::tooltip::Tooltip::text(
                            self.push_label(theme).text().clone(),
                        )),
                    )
            } else {
                controls.child(pull_push())
            };
            div()
                .flex_shrink_0()
                .px(px(m.panel_pad_x))
                .when(self.sections == Sections::All, |header| {
                    header.child(self.publish_title(theme, m))
                })
                .child(controls)
        } else if let Some(branch) = &self.sync.publish {
            self.publish_header(branch, theme, m, window, cx)
        } else {
            div()
                .flex_shrink_0()
                .mt(px(m.git_unsynced_top))
                .pl(px(m.panel_pad_x + m.git_header_pad_x))
                .pr(px(m.git_sync_right))
                .h(px(m.git_header_height))
                .when(cfg!(target_os = "windows"), |d| {
                    d.line_height(px(m.button_height))
                })
                .flex()
                .items_center()
                .child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.text_primary)
                        .min_w_0()
                        .overflow_hidden()
                        .child(fitted("Unsynced commits").compact(Some("Sync".into()))),
                )
                .child(
                    div()
                        .ml(px(m.panel_pad_x))
                        .flex_shrink_0()
                        .max_w(px(m.git_sync_button_width))
                        .overflow_hidden()
                        .text_color(theme.text_secondary)
                        .child(fitted(format!("↑{ahead} ↓{behind}"))),
                )
                .child(div().flex_1().min_w(px(m.history_chip_gap)))
                .child(pull_push())
        };
        let publishing = self.sync.publish.is_some();
        let branch_row = |remote: bool| {
            let (name, count, open) = if remote {
                (
                    self.upstream.clone().unwrap_or_default(),
                    behind,
                    self.sync.open_remote,
                )
            } else {
                (
                    self.branch.clone().unwrap_or_default(),
                    ahead,
                    !self.sync.closed_local,
                )
            };
            let (border, text) = if remote {
                (
                    theme.git_branch_tag_remote_border,
                    theme.git_branch_tag_remote_text,
                )
            } else {
                (theme.git_branch_tag_border, theme.git_branch_tag_text)
            };
            let fold = entity.clone();
            let fold_press = entity.clone();
            let row_stop = if remote { &st.remote } else { &st.local };
            let row_focused = row_stop.is_focused(window);
            let toggle = move |this: &mut Self, cx: &mut Context<Self>| {
                if remote {
                    this.sync.open_remote = !this.sync.open_remote;
                } else {
                    this.sync.closed_local = !this.sync.closed_local;
                }
                cx.notify();
            };
            let expandable = if remote {
                !self.sync.incoming.is_empty()
            } else {
                !self.sync.outgoing.is_empty()
            };
            let row = div()
                .id(if remote {
                    "git-sync-remote"
                } else {
                    "git-sync-local"
                })
                .flex_shrink_0()
                .h(px(m.git_sync_row))
                .when(cfg!(target_os = "windows"), |d| {
                    d.line_height(px(m.button_height))
                })
                .pr(px((m.git_sync_right - m.panel_pad_x).max(0.)))
                .flex()
                .items_center()
                .when(expandable, |d| {
                    d.cursor_pointer()
                        .on_click(move |_, _, cx| fold.update(cx, toggle))
                })
                .child(
                    div()
                        .w(px(m.git_sync_chip_x))
                        .flex_shrink_0()
                        .flex()
                        .justify_center()
                        .child(icon(
                            if open && expandable {
                                "expui/general/chevronDown"
                            } else {
                                "expui/general/chevronRight"
                            },
                            m.icon_size,
                            if expandable {
                                theme.icon_primary
                            } else {
                                theme.text_disabled
                            },
                        )),
                )
                .child(
                    branch_chip(m, window)
                        .id(if remote {
                            "git-remote-name"
                        } else {
                            "git-local-name"
                        })
                        .tooltip(crate::tooltip::Tooltip::text(name.clone()))
                        .mt(px(row_margin(m.git_chip_height)))
                        .min_w_0()
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .border_color(border)
                        .text_color(text)
                        .child(
                            div()
                                .min_w_0()
                                .overflow_hidden()
                                .child(crate::label::fitted(name).middle()),
                        ),
                )
                .when(!publishing, |row| {
                    let action = if remote {
                        button(
                            "git-sync-pull",
                            "Pull",
                            &st.remote_pull,
                            self.pull_event(false),
                            true,
                        )
                    } else {
                        button(
                            "git-sync-push",
                            "Push",
                            &st.local_push,
                            GitToolEvent::Push,
                            self.can_push(),
                        )
                    };
                    row.child(
                        div()
                            .flex_shrink_0()
                            .max_w(px(2. * m.icon_size))
                            .overflow_hidden()
                            .ml(px(m.git_count_gap))
                            .text_color(theme.text_secondary)
                            .child(fitted(count.to_string())),
                    )
                    .child(div().flex_1().min_w(px(m.git_count_gap)))
                    .child(
                        action
                            .mt(px(row_margin(m.button_height)))
                            .when(layout.narrow, |a| a.px(px(m.git_rows_gap)))
                            .when(!layout.narrow, |a| a.w(px(m.git_sync_button_width))),
                    )
                });
            if !expandable {
                return row.into_any_element();
            }
            // The chevron and the chip are one stop: a key opens or closes
            // the branch's commits (Fleet's ring went round the chevron).
            focus_cycle::ring(
                focus_cycle::stop(row, row_stop, move |_, cx| fold_press.update(cx, toggle)),
                row_focused,
                m.popup_row_radius,
                theme,
                m,
            )
            .into_any_element()
        };
        let commits = |lane| {
            commit_rows(
                self,
                lane,
                self.sync.visible(lane).iter(),
                theme,
                m,
                window,
                cx,
            )
        };
        let mut body: Vec<gpui::AnyElement> = vec![branch_row(false)];
        body.extend(commits(Lane::Outgoing));
        if !publishing {
            body.push(branch_row(true));
            body.extend(commits(Lane::Incoming));
        }
        git_section("git-commits-section", 0.)
            .child(header)
            .child(focus_cycle::scrolls(&self.sync_scroll))
            .child(
                git_list(
                    crate::list::keys(
                        div()
                            .id("git-sync")
                            .key_context(crate::list::context("GitCommits"))
                            .children(body),
                        cx,
                    ),
                    "git-sync-bar",
                    &self.sync_scroll,
                    theme,
                    m,
                )
                .mt(px(m.git_sync_gap))
                .min_h(px(m.git_sync_row)),
            )
            .child(focus_cycle::scrolls_end())
    }
}
