use super::*;
use crate::tooltip::Tooltip;
use HistoryChip::{Author, Branch, Scope};

#[derive(Clone, Copy, Debug)]
struct Chip {
    width: f32,
    label: bool,
}

struct Row {
    chips: [Chip; 3],
    chevron: f32,
}

impl Row {
    fn fit(width: f32, labels: [f32; 3], m: &Metrics) -> Self {
        let room = width - 2. * m.history_chip_gap;
        let padding = m.history_chip_pad_left + m.history_chip_pad_right + m.history_chip_icon_gap;
        let mut chips = labels.map(|width| Chip {
            width: width.ceil().max(2. * m.ui_font_size) + padding + m.icon_size,
            label: width > 0.,
        });
        let path_room = room - chips[Branch as usize].width - chips[Author as usize].width;
        let scope = &mut chips[Scope as usize];
        if scope.width > path_room {
            scope.width = scope.width.min(m.history_scope_max_width);
        }
        if scope.width <= path_room && chips.iter().all(|c| c.label) {
            return Self {
                chips,
                chevron: m.icon_size,
            };
        }

        let icon = m.icon_size + m.button_chevron_box + 2. * m.history_chip_pad_right;
        let mut extra = room - 3. * icon;
        if extra < 0. {
            return Self {
                chips: [Chip {
                    width: (room / 3.).max(0.),
                    label: false,
                }; 3],
                chevron: 0.,
            };
        }
        let mut order = [Branch, Scope, Author];
        order.sort_by(|&a, &b| labels[a as usize].total_cmp(&labels[b as usize]));
        for which in order {
            let i = which as usize;
            let width = labels[i].ceil() + padding + m.button_chevron_box;
            if chips[i].label && width <= icon + extra {
                chips[i].width = width;
                extra -= width - icon;
            } else {
                chips[i] = Chip {
                    width: icon,
                    label: false,
                };
            }
        }
        Self {
            chips,
            chevron: m.button_chevron_box,
        }
    }
}

impl HistoryTool {
    pub(super) fn filter_row(&self, width: f32, window: &Window, cx: &Context<Self>) -> gpui::Div {
        let theme = cx.global::<Theme>();
        let m = Metrics::for_git(window, cx);
        let branch = self.branch_text().to_owned();
        let scope = match &self.file {
            Some(file) => file
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned(),
            None => self
                .repo
                .as_ref()
                .map(|r| git_root_label(&r.root))
                .unwrap_or_default(),
        };
        let author = self
            .author
            .as_ref()
            .map(AuthorFilter::label)
            .unwrap_or_else(|| "all users".into());
        let labels = [&branch, &scope, &author].map(|s| theme.ui_text_width(s, window));
        let row = Row::fit(width, labels, &m);
        let chip = |which: HistoryChip, id: &'static str, label: String| {
            let (role, glyph, active) = match which {
                Branch => ("Branch", "weep/git-branch", self.chosen_branch.is_some()),
                Scope => ("Path", "expui/nodes/folder", self.file.is_some()),
                Author => ("Author", "expui/general/user", self.author.is_some()),
            };
            let value = match which {
                Scope => self.file.as_ref().map(|p| p.display().to_string()),
                Author => self.author.as_ref().map(|a| a.name().to_owned()),
                Branch => None,
            }
            .unwrap_or_else(|| label.clone());
            let open = self.open_chip == Some(which);
            let entity = cx.entity();
            let press = entity.clone();
            let bounds = self.chip_bounds.clone();
            let i = which as usize;
            let handle = &self.chip_focus[i];
            let layout = row.chips[i];
            let tint = if active {
                theme.ghost_on_text
            } else {
                theme.icon_primary
            };
            let hover = if active {
                theme.ghost_on_hovered
            } else {
                theme.ghost_hovered
            };
            let chip = div()
                .id(id)
                .relative()
                .flex_shrink_0()
                .w(px(layout.width))
                .h(px(m.history_chip_height))
                .flex()
                .items_center()
                .rounded(px(m.history_chip_radius))
                .whitespace_nowrap()
                .text_color(theme.text_tertiary)
                .cursor_pointer()
                .when(active, |d| d.bg(theme.ghost_on_bg).text_color(tint))
                .hover(move |d| d.bg(hover))
                .when(open, |d| d.bg(hover))
                .tooltip(Tooltip::with_detail(role, value))
                .on_click(move |event, _, cx| {
                    entity.update(cx, |this, cx| {
                        let at = this.menu_anchor(which, cx).unwrap_or(event.position());
                        cx.emit(HistoryToolEvent::Chip(which, at));
                    });
                })
                .child(
                    gpui::canvas(
                        move |b, _, _| {
                            let mut all = bounds.get();
                            all[i] = b;
                            bounds.set(all);
                        },
                        |_, _, _, _| {},
                    )
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full(),
                )
                .map(|d| {
                    if layout.label {
                        d.pl(px(m.history_chip_pad_left))
                            .pr(px(m.history_chip_pad_right))
                            .gap(px(m.history_chip_icon_gap))
                            .child(div().min_w_0().overflow_hidden().child(fitted(label)))
                    } else {
                        d.justify_center().child(icon(glyph, m.icon_size, tint))
                    }
                })
                .when(row.chevron > 0., |d| {
                    d.child(icon(
                        if open {
                            "expui/general/chevronUp"
                        } else {
                            "expui/general/chevronDown"
                        },
                        row.chevron,
                        tint,
                    ))
                });
            focus_cycle::ring(
                focus_cycle::stop(chip, handle, move |_, cx| {
                    press.update(cx, |this, cx| this.press_chip(which, cx))
                }),
                handle.is_focused(window),
                m.history_chip_radius,
                theme,
                &m,
            )
        };
        div()
            .size_full()
            .map(|d| theme.ui_text(d))
            .flex()
            .items_center()
            .gap(px(m.history_chip_gap))
            .child(chip(Branch, "history-branch", branch))
            .child(chip(Scope, "history-scope", scope))
            .child(chip(Author, "history-author", author))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn narrow_panels_keep_three_menus_and_whole_labels_in_one_row() {
        for (panel, zoom, labels) in [
            (258., 2., [false, false, false]),
            (256., 1.8, [false, false, false]),
            (313., 1.55, [true, false, true]),
            (330., 1.15, [true, true, true]),
        ] {
            let m = Metrics::at(zoom);
            let width = panel - 2. * (m.panel_pad_x + m.git_header_pad_x) - m.history_chip_x;
            let text = [30., 108., 49.].map(|w| w * zoom);
            let row = Row::fit(width, text, &m);
            assert_eq!(row.chips.map(|c| c.label), labels);
            assert!(row.chevron > 0.);
            let used = row.chips.iter().map(|c| c.width).sum::<f32>() + 2. * m.history_chip_gap;
            assert!(used <= width);
            for (chip, text) in row.chips.into_iter().zip(text) {
                let content = if chip.label {
                    text + m.history_chip_pad_left
                        + m.history_chip_pad_right
                        + m.history_chip_icon_gap
                } else {
                    m.icon_size
                };
                assert!(chip.width >= content + row.chevron);
            }
        }
    }

    #[test]
    fn a_long_branch_or_author_does_not_hide_a_short_file_name() {
        let m = Metrics::at(1.);
        let row = Row::fit(180., [400., 62., 300.], &m);
        assert_eq!(row.chips.map(|c| c.label), [false, true, false]);
        let wide = Row::fit(480., [30., 270., 49.], &m);
        assert!(wide.chips.iter().all(|c| c.label));
        assert!(wide.chips[Scope as usize].width >= 270. + wide.chevron);
        assert_eq!(wide.chevron, m.icon_size);
    }

    #[test]
    fn a_thin_split_drops_chevrons_before_losing_a_filter() {
        let m = Metrics::at(2.);
        let row = Row::fit(160., [90., 76., 82.], &m);
        assert_eq!(row.chevron, 0.);
        assert!(row.chips.iter().all(|c| !c.label && c.width >= m.icon_size));
    }
}
