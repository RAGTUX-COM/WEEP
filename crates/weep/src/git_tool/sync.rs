//! The lower Git pane. Publish a local branch, or inspect both directions
//! of an existing upstream before pulling and pushing.

use super::*;

impl GitTool {
    pub(super) fn render_publish(
        &self,
        theme: &Theme,
        m: &Metrics,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let local: Vec<_> = self.commits.iter().collect();
        let commits: Vec<_> = (0..local.len())
            .map(|ix| commit_row(self, Lane::Local, &local, ix, theme, m, window, cx))
            .collect();
        let branch: SharedString = self.branch.clone().unwrap_or_default().into();
        let st = &self.stops;
        let chip_focused = st.chip.is_focused(window);
        let chip_at = st.chip_at.clone();
        let push_entity = cx.entity();
        let chip_entity = cx.entity();
        let push_press = cx.entity();
        let chip_press = cx.entity();
        git_section("git-commits-section", 0.)
            .child(
                div()
                    .flex_shrink_0()
                    .mt(px(m.git_unsynced_top))
                    .px(px(m.panel_pad_x + m.git_publish_inset))
                    .h(px(m.git_header_height))
                    .flex()
                    .items_center()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme.text_primary)
                    .child(SharedString::from(format!(
                        "Unsynced commits ↑{}",
                        self.unsynced
                    ))),
            )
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
                        .child(div().min_w_0().truncate().child(self.push_label(theme)))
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
                            div()
                                .id("git-branch-chip")
                                .child(focus_cycle::bounds(chip_at))
                                .h(px(m.git_chip_height))
                                .px(px(m.git_chip_pad_x))
                                .flex()
                                .items_center()
                                .gap(px(m.git_chip_pad_x / 4.))
                                .rounded(px(m.button_radius))
                                .border(px(m.control_border))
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
                            .track_focus(&st.commits)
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
        window: &Window,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let entity = cx.entity();
        let st = &self.stops;
        let ahead = self.sync.outgoing.len().max(self.unsynced);
        let behind = self.sync.incoming.len().max(self.sync.behind);
        let button = |id: &'static str, label: &'static str, enabled: bool, focused: bool| {
            if enabled {
                crate::dialog::button(
                    id,
                    label.into(),
                    crate::dialog::ButtonKind::Secondary,
                    focused,
                    theme,
                    m,
                )
            } else {
                crate::diff_view::disabled_button(id, label.into(), theme, m)
            }
        };
        let both = entity.clone();
        let both_press = entity.clone();
        let header = div()
            .flex_shrink_0()
            .mt(px(m.git_unsynced_top))
            .pl(px(m.panel_pad_x + m.git_header_pad_x))
            .pr(px(m.git_sync_right))
            .h(px(m.git_header_height))
            .flex()
            .items_center()
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme.text_primary)
                    .min_w_0()
                    .overflow_hidden()
                    .child(crate::label::fitted("Unsynced commits")),
            )
            .child(
                div()
                    .ml(px(m.panel_pad_x))
                    .flex_shrink_0()
                    .text_color(theme.text_secondary)
                    .child(SharedString::from(format!("↑{ahead} ↓{behind}"))),
            )
            .child(div().flex_1().min_w(px(m.history_chip_gap)))
            .child(focus_cycle::stop(
                button(
                    "git-pull-push",
                    "Pull & Push",
                    true,
                    st.pull_push.is_focused(window),
                )
                .px(px(m.text_button_pad_x + m.zoom - m.control_border))
                .flex_shrink_0()
                .on_click(move |_, _, cx| {
                    both.update(cx, |_, cx| cx.emit(GitToolEvent::Pull { then_push: true }))
                }),
                &st.pull_push,
                move |_, cx| {
                    both_press.update(cx, |_, cx| cx.emit(GitToolEvent::Pull { then_push: true }))
                },
            ));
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
            let act = entity.clone();
            let act_press = entity.clone();
            let (row_stop, act_stop) = if remote {
                (&st.remote, &st.remote_pull)
            } else {
                (&st.local, &st.local_push)
            };
            let emit = move |cx: &mut Context<Self>| {
                cx.emit(if remote {
                    GitToolEvent::Pull { then_push: false }
                } else {
                    GitToolEvent::Push
                })
            };
            let enabled = remote || self.can_push();
            let action = if remote {
                button("git-sync-pull", "Pull", true, act_stop.is_focused(window))
            } else {
                button(
                    "git-sync-push",
                    "Push",
                    enabled,
                    act_stop.is_focused(window),
                )
            }
            .w(px(m.git_sync_button_width))
            .flex_shrink_0()
            .on_click(move |_, _, cx| {
                cx.stop_propagation();
                if enabled {
                    act.update(cx, |_, cx| emit(cx));
                }
            })
            .when(enabled, |button| {
                focus_cycle::stop(button, act_stop, move |_, cx| {
                    act_press.update(cx, |_, cx| emit(cx))
                })
            });
            let row_focused = row_stop.is_focused(window);
            let toggle = move |this: &mut Self, cx: &mut Context<Self>| {
                if remote {
                    this.sync.open_remote = !this.sync.open_remote;
                } else {
                    this.sync.closed_local = !this.sync.closed_local;
                }
                cx.notify();
            };
            let row = div()
                .id(if remote {
                    "git-sync-remote"
                } else {
                    "git-sync-local"
                })
                .flex_shrink_0()
                .h(px(m.git_sync_row))
                .pr(px((m.git_sync_right - m.panel_pad_x).max(0.)))
                .flex()
                .items_center()
                .cursor_pointer()
                .on_click(move |_, _, cx| fold.update(cx, toggle))
                .child(
                    div()
                        .w(px(m.git_sync_chip_x))
                        .flex_shrink_0()
                        .flex()
                        .justify_center()
                        .child(icon(
                            if open {
                                "expui/general/chevronDown"
                            } else {
                                "expui/general/chevronRight"
                            },
                            m.icon_size,
                            theme.icon_secondary,
                        )),
                )
                .child(
                    div()
                        .h(px(m.git_chip_height))
                        .px(px(m.git_chip_pad_x))
                        .min_w_0()
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .flex()
                        .items_center()
                        .rounded(px(m.button_radius))
                        .border(px(m.control_border))
                        .border_color(border)
                        .text_color(text)
                        .child(
                            div()
                                .min_w_0()
                                .overflow_hidden()
                                .child(crate::label::fitted(name).middle()),
                        ),
                )
                .child(
                    div()
                        .flex_shrink_0()
                        .ml(px(m.git_count_gap))
                        .text_color(theme.text_secondary)
                        .child(SharedString::from(count.to_string())),
                )
                .child(div().flex_1().min_w(px(m.git_count_gap)))
                .child(action);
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
        let commits = |list: &[Commit], lane| {
            let refs: Vec<_> = list.iter().collect();
            (0..refs.len())
                .map(|ix| {
                    commit_row(self, lane, &refs, ix, theme, m, window, cx).into_any_element()
                })
                .collect::<Vec<_>>()
        };
        let mut body: Vec<gpui::AnyElement> = vec![branch_row(false)];
        if !self.sync.closed_local {
            body.extend(commits(&self.sync.outgoing, Lane::Outgoing));
        }
        body.push(branch_row(true));
        if self.sync.open_remote {
            body.extend(commits(&self.sync.incoming, Lane::Incoming));
        }
        git_section("git-commits-section", 0.)
            .child(header)
            .child(focus_cycle::scrolls(&self.sync_scroll))
            .child(
                git_list(
                    crate::list::keys(
                        div()
                            .id("git-sync")
                            .track_focus(&st.commits)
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
