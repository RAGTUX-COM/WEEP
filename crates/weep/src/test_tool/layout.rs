use super::{Button, Metrics, STACK_BELOW, TREE_SHARE};

pub(super) struct Layout {
    pub tree_height: Option<f32>,
    pub tree_width: f32,
    pub gap: f32,
    pub inline: bool,
}

impl Layout {
    pub fn fit(width: f32, height: f32, line: f32, m: &Metrics) -> Self {
        let header = m.breakpoints_top + m.breakpoints_header + m.debug_splitter;
        let row = m.tree_row_height;
        let pair = row + m.debug_splitter + line;
        let stacked = width < STACK_BELOW * m.zoom && height >= pair;
        let minimum = if stacked { pair } else { row.max(line) };
        let inline = height < header + minimum;
        let body = if inline { height } else { height - header };
        let gap = m.debug_splitter_gap.min(((body - minimum) / 3.).max(0.));
        let tree_height = stacked.then(|| {
            let room = body - m.debug_splitter - 3. * gap;
            let share = (room * 0.5).min(room - line);
            (share / row).floor().max(1.) * row
        });
        Self {
            tree_height,
            tree_width: if stacked { width } else { width * TREE_SHARE },
            gap,
            inline,
        }
    }

    pub fn output_width(&self, width: f32, m: &Metrics) -> f32 {
        if self.tree_height.is_some() {
            width
        } else {
            width - self.tree_width - m.debug_splitter
        }
    }
}

pub(super) struct Actions {
    pub visible: Vec<Button>,
    pub more: bool,
}

impl Actions {
    pub fn fit(
        buttons: Vec<Button>,
        width: f32,
        running: bool,
        compare: bool,
        m: &Metrics,
    ) -> Self {
        let fits =
            |slots: usize| slots as f32 * (m.debug_toolbar_button + m.debug_toolbar_gap) <= width;
        if fits(buttons.len()) {
            return Self {
                visible: buttons,
                more: false,
            };
        }
        let mut visible = Vec::new();
        if fits(2) {
            visible.push(if running { Button::Stop } else { Button::Rerun });
        }
        if fits(3) && compare {
            visible.push(Button::Compare);
        }
        Self {
            visible,
            more: true,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn small_panels_keep_a_result_and_a_line_of_output() {
        for zoom in [0.8, 1., 1.15, 1.55, 1.8, 2.] {
            let m = Metrics::at(zoom);
            let line = (22. * zoom).round();
            for w in [251., 301., 386., 710., 1523.] {
                for h in [144., 198., 261., 578.] {
                    let fit = Layout::fit(w, h, line, &m);
                    let head = if fit.inline {
                        0.
                    } else {
                        m.breakpoints_header + m.breakpoints_top + m.debug_splitter
                    };
                    let body = h - head;
                    assert!(fit.output_width(w, &m) > 2. * m.run_tool_pad_x);
                    if let Some(tree) = fit.tree_height {
                        assert!(tree >= m.tree_row_height);
                        let output = body - tree - m.debug_splitter - 3. * fit.gap;
                        assert!(output.round() >= line, "{zoom} {w} {h} {output}");
                    } else {
                        assert!(body - fit.gap >= m.tree_row_height);
                        assert!(body - 2. * fit.gap >= line);
                    }
                }
            }
        }
    }

    #[test]
    fn compact_actions_reserve_the_menu_and_prioritize_stop_and_compare() {
        let m = Metrics::at(1.55);
        let unit = m.debug_toolbar_button + m.debug_toolbar_gap;
        let fit = |slots: usize, running| {
            Actions::fit(Button::shown(true), slots as f32 * unit, running, true, &m)
        };
        assert!(fit(1, false).visible.is_empty());
        assert_eq!(fit(2, true).visible, [Button::Stop]);
        assert_eq!(fit(3, false).visible, [Button::Rerun, Button::Compare]);
        assert!(fit(6, false).more);
        assert_eq!(fit(7, false).visible, Button::ALL);
        assert!(!fit(7, false).more);
    }
}
