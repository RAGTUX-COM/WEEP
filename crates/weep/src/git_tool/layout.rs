use super::{scrollbar, Metrics};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Sections {
    #[default]
    All,
    Changes,
    Commits,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum SyncForm {
    Local,
    Publish,
    Upstream,
    Rebase,
}

pub(super) struct Layout {
    pub sections: Sections,
    pub stack_sync: bool,
    pub narrow: bool,
    pub changes: f32,
    pub files: f32,
    pub sync: f32,
    pub check_right: f32,
    pub indent_limit: f32,
    pub actions: Actions,
    field_max: f32,
}

pub(super) struct Actions {
    pub pad: f32,
    pub gap: f32,
    height: f32,
}

impl Actions {
    fn fit(width: f32, steps: &[f32], m: &Metrics) -> Self {
        let pad = m.text_button_pad_x + m.button_pad_x;
        let full = steps.iter().sum::<f32>()
            + steps.len() as f32 * (2. * (pad + m.control_border) + m.git_button_gap)
            + m.search_sliders_button;
        let (pad, gap) = if full > width {
            (m.git_rows_gap, m.git_rows_gap)
        } else {
            (pad, m.git_button_gap)
        };
        let mut height = m.button_height;
        let mut left = width;
        for w in steps
            .iter()
            .map(|w| w + 2. * (pad + m.control_border))
            .chain([m.search_sliders_button])
        {
            if w > left && left < width {
                height += gap + m.button_height;
                left = width;
            }
            left -= w + gap;
        }
        Self { pad, gap, height }
    }
}

impl Layout {
    pub fn fit(
        size: gpui::Size<gpui::Pixels>,
        form: SyncForm,
        steps: &[f32],
        head_only: bool,
        error: bool,
        m: &mut Metrics,
    ) -> Self {
        let width = f32::from(size.width) - 2. * m.panel_pad_x;
        let height = f32::from(size.height);
        let check_right = m
            .git_checkbox_right
            .max(scrollbar::zone(m.scrollbar_thumb, m) - m.panel_pad_x);
        let caption = width - m.checkbox - check_right - 2. * m.git_row_action - m.git_rows_gap;
        let narrow = caption < m.git_name_x + 3. * m.icon_size;
        if narrow {
            m.git_count_gap = m.history_chip_gap;
            m.git_sync_chip_x = m.icon_size;
            m.git_chip_pad_x = m.git_rows_gap;
            m.git_chip_x = m.git_header_pad_x;
            m.git_publish_inset = 0.;
        }
        let name = if narrow {
            m.icon_size + m.git_rows_gap
        } else {
            m.git_name_x
        };
        let caption = if narrow {
            caption + m.git_row_action
        } else {
            caption
        };
        let indent_limit = (caption - name - 2. * m.icon_size).max(0.);
        let actions = Actions::fit(width, steps, m);
        let mut files = m.git_header_height + m.git_rows_gap + m.git_row;
        if head_only {
            files += m.git_header_height;
        }
        let changes = |m: &Metrics| {
            m.git_field_top
                + m.git_field_height
                + m.git_button_gap
                + actions.height
                + m.git_header_gap
                + files
                + if error {
                    m.git_button_gap + 2. * m.git_publish_line
                } else {
                    0.
                }
        };
        let space = height - m.git_split_gap;
        let half = space / 2.;
        let compact = if form == SyncForm::Rebase {
            height < changes(m)
        } else {
            half < changes(m).max(form.height(narrow, m))
        };
        if compact {
            m.git_button_gap = m.git_rows_gap;
            m.git_header_gap = m.git_rows_gap;
            m.git_unsynced_top = m.git_rows_gap;
            m.git_push_gap = m.git_rows_gap;
            m.git_push_height = m.button_height;
            m.git_chip_gap = m.git_rows_gap;
            m.git_commits_gap = m.git_rows_gap;
            m.git_publish_gap = m.git_rows_gap;
            m.git_sync_gap = m.git_rows_gap;
        }
        let stack_sync = narrow || (compact && form == SyncForm::Publish);
        let sync = form.height(stack_sync, m);
        let changes = changes(m);
        let (sections, room) = if form == SyncForm::Rebase {
            (Sections::All, height)
        } else if changes + sync > space {
            (Sections::Changes, space - m.git_header_height)
        } else {
            (Sections::All, half.min(space - sync))
        };
        Self {
            sections,
            stack_sync,
            narrow,
            changes,
            files,
            sync,
            check_right,
            indent_limit,
            actions,
            field_max: m.git_field_height + (room - changes).max(0.),
        }
    }

    pub fn message_height(&self, lines: usize, m: &Metrics) -> f32 {
        let row = crate::input::multiline_line_height(m);
        let edges = 2. * m.control_border;
        let capacity = ((self.field_max - edges) / row).floor();
        (row * capacity.min(lines as f32) + edges).max(m.git_field_height)
    }
}

impl SyncForm {
    fn height(self, stack: bool, m: &Metrics) -> f32 {
        let title = m.git_unsynced_top + m.git_header_height;
        let branch = m.git_sync_gap + m.git_sync_row;
        let controls = match self {
            Self::Rebase => return 0.,
            Self::Local => {
                title
                    + m.git_push_gap
                    + m.git_push_height
                    + m.git_chip_gap
                    + m.git_chip_height
                    + m.git_commits_gap
            }
            Self::Upstream if stack => title + m.git_sync_gap + m.button_height + branch,
            Self::Upstream => title + branch,
            Self::Publish if stack => {
                m.git_sync_gap
                    + m.git_publish_gap
                    + m.git_publish_line
                    + m.git_sync_gap
                    + m.button_height
                    + branch
            }
            Self::Publish => {
                m.git_sync_gap
                    + 2. * m.git_publish_gap
                    + 3. * m.git_publish_line
                    + 2. * m.git_publish_pad
                    + branch
            }
        };
        controls + m.history_commit_height.max(m.git_sync_row)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{px, size};

    #[test]
    fn the_first_file_and_sync_toggle_fit_even_in_short_panels() {
        for (w, h, zoom) in [
            (256., 251., 1.8),
            (258., 352., 2.),
            (313., 321., 1.55),
            (313., 486., 1.55),
        ] {
            for form in [SyncForm::Local, SyncForm::Publish, SyncForm::Upstream] {
                let mut m = Metrics::at(zoom);
                let layout = Layout::fit(size(px(w), px(h)), form, &[], false, false, &mut m);
                let controls = m.git_field_top
                    + layout.message_height(7, &m)
                    + m.git_button_gap
                    + m.button_height
                    + m.git_header_gap;
                let view = match layout.sections {
                    Sections::All => {
                        assert!(layout.changes + layout.sync + m.git_split_gap <= h);
                        let available = h - m.git_split_gap;
                        (available / 2.)
                            .min(available - layout.sync)
                            .max(layout.changes)
                    }
                    Sections::Changes => h - m.git_split_gap - m.git_header_height,
                    Sections::Commits => panic!("a new panel must show the changed files"),
                };
                let first_file = m.git_header_height + m.git_rows_gap + m.git_row;
                assert!(view.round() >= (controls + first_file).round());
                if w <= 258. {
                    assert!(layout.narrow);
                    assert_eq!(layout.sections, Sections::Changes);
                }
                if h == 486. {
                    assert_eq!(layout.sections, Sections::All);
                }
            }
        }
    }

    #[test]
    fn a_scrolled_message_keeps_the_first_visible_line_intact() {
        let mut m = Metrics::at(2.);
        let layout = Layout::fit(
            size(px(258.), px(352.)),
            SyncForm::Upstream,
            &[],
            false,
            false,
            &mut m,
        );
        let text = layout.message_height(7, &m) - 2. * m.control_border;
        let line = crate::input::multiline_line_height(&m);
        assert_eq!(text, 4. * line);
    }

    #[test]
    fn a_tall_narrow_panel_keeps_the_whole_draft_and_a_short_wide_one_scrolls_it() {
        let mut m = Metrics::at(1.);
        let full = 7. * crate::input::multiline_line_height(&m) + 2. * m.control_border;
        let form = SyncForm::Upstream;
        let tall = Layout::fit(size(px(140.), px(560.)), form, &[], false, false, &mut m);
        assert!(tall.narrow && tall.stack_sync);
        assert_eq!(tall.sections, Sections::All);
        assert_eq!(tall.message_height(7, &m), full);
        let mut m = Metrics::at(1.);
        let short = Layout::fit(size(px(320.), px(139.)), form, &[], false, false, &mut m);
        assert!(!short.narrow);
        assert_eq!(short.sections, Sections::Changes);
        assert!((m.git_field_height..full).contains(&short.message_height(7, &m)));
    }

    #[test]
    fn large_panels_keep_the_measured_controls_and_two_sections() {
        for form in [SyncForm::Local, SyncForm::Publish, SyncForm::Upstream] {
            let mut m = Metrics::at(1.);
            let layout = Layout::fit(size(px(320.), px(560.)), form, &[], false, false, &mut m);
            assert_eq!(layout.sections, Sections::All);
            assert!(!layout.narrow);
            assert_eq!(m, Metrics::at(1.));
        }
    }

    #[test]
    fn wrapped_merge_actions_and_amend_headers_leave_a_file_row() {
        let mut m = Metrics::at(1.);
        let small = size(px(130.), px(179.));
        let merge = Layout::fit(small, SyncForm::Upstream, &[58., 36.], false, false, &mut m);
        assert_eq!(merge.sections, Sections::Changes);
        assert!(merge.changes + m.git_split_gap + m.git_header_height <= 179.);
        assert!(merge.changes >= m.git_field_height + 2. * m.button_height + merge.files);
        let mut m = Metrics::at(1.);
        let amend = Layout::fit(small, SyncForm::Local, &[], true, false, &mut m);
        assert!(amend.files >= 2. * m.git_header_height + m.git_row);
        let mut m = Metrics::at(1.);
        let rebase = Layout::fit(
            small,
            SyncForm::Rebase,
            &[58., 26., 36.],
            false,
            true,
            &mut m,
        );
        assert_eq!(rebase.sync, 0.);
        assert_eq!(rebase.sections, Sections::All);
        assert!(rebase.changes <= 179.);
    }
}
