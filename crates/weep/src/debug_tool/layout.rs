use super::{metrics, Metrics, SessionState, ToolbarButton};

pub(super) struct Toolbar {
    pub buttons: Vec<ToolbarButton>,
    pub gap: f32,
    pub more: bool,
}

impl Toolbar {
    pub fn fit(width: f32, state: &SessionState, m: &Metrics) -> Self {
        let room = (width - 2. * (m.panel_pad_x + m.debug_section_pad_x)).max(0.);
        let button = m.debug_toolbar_button;
        let min_gap = m.debug_section_pad_x;
        let count = ToolbarButton::ALL.len() as f32;
        let gap = (room - count * button) / (count - 1.);
        if gap >= min_gap {
            return Self {
                buttons: ToolbarButton::ALL.to_vec(),
                gap: gap.min(m.debug_toolbar_gap),
                more: false,
            };
        }

        use ToolbarButton::*;
        let primary = if state.is_stopped() { Resume } else { Pause };
        let mut buttons = vec![primary, Stop, StepOver, StepInto, StepOut, Restart];
        let slots = ((room + min_gap) / (button + min_gap)).floor() as usize;
        buttons.truncate(slots.saturating_sub(1));
        Self {
            buttons,
            gap: min_gap,
            more: true,
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
pub(super) struct Sections {
    pub processes: f32,
    pub threads: f32,
    pub variables: f32,
}

impl Sections {
    pub fn fit(height: f32, sessions: usize, m: &mut Metrics) -> Self {
        let row = m.tree_row_height;
        let splitters = 2. * m.debug_splitter;
        let headings = 3. * (m.debug_section_top + m.debug_section_header)
            + 2. * m.debug_splitter_gap
            + m.debug_processes_bottom;
        if height < headings + splitters + 5. * row {
            m.debug_section_header = row;
            m.debug_splitter_gap = 0.;
            m.debug_section_top = 0.;
            m.debug_processes_bottom = 0.;
        }

        let title = m.debug_section_top + m.debug_section_header;
        let lower_title = title + m.debug_splitter_gap;
        let fixed = title + m.debug_processes_bottom + splitters + 2. * lower_title;
        let visible = ((height - fixed) / row - 4.).floor().max(1.);
        let processes = title + m.debug_processes_bottom + row * visible.min(sessions as f32);
        let floor = lower_title + row;
        let lower = (height - splitters - processes).max(2. * floor);
        let frames_min = if lower >= 2. * (floor + row) {
            floor + row
        } else {
            floor
        };
        let threads = (lower * metrics::DEBUG_FRAMES_SHARE).max(frames_min);
        Self {
            processes,
            threads,
            variables: lower - threads,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_toolbar_keeps_its_hit_boxes_and_an_overflow_slot() {
        let stopped = SessionState::Stopped {
            reason: "breakpoint".into(),
            description: None,
        };
        for zoom in [0.8, 1., 1.15, 1.55, 1.7, 2.] {
            let m = Metrics::at(zoom);
            for width in [95., 142., 200., 214., 300., 425.] {
                for state in [&stopped, &SessionState::Running] {
                    let bar = Toolbar::fit(width * zoom, state, &m);
                    let slots = (bar.buttons.len() + usize::from(bar.more)) as f32;
                    let used = slots * m.debug_toolbar_button + (slots - 1.) * bar.gap;
                    assert!(
                        used + 2. * (m.panel_pad_x + m.debug_section_pad_x) <= width * zoom + 0.01
                    );
                    assert!(bar.buttons.contains(&ToolbarButton::Stop));
                    if bar.more {
                        assert!(bar.buttons[0].enabled(state, true));
                    } else {
                        assert_eq!(bar.buttons, ToolbarButton::ALL);
                    }
                }
            }
        }
    }

    #[test]
    fn every_section_has_a_heading_and_a_row_even_when_the_tool_must_scroll() {
        for zoom in [0.8, 1., 1.55, 1.7, 2.] {
            for height in [112., 165., 190., 240., 313., 500., 780.] {
                for sessions in [1, 2, 10, 100] {
                    let mut m = Metrics::at(zoom);
                    let h = height * zoom;
                    let sections = Sections::fit(h, sessions, &mut m);
                    let minimum = m.debug_section_header + m.debug_section_top + m.tree_row_height;
                    assert!(sections.processes >= minimum + m.debug_processes_bottom - 0.01);
                    assert!(sections.threads >= minimum + m.debug_splitter_gap - 0.01);
                    assert!(sections.variables >= minimum + m.debug_splitter_gap - 0.01);
                    let total = sections.processes
                        + 2. * m.debug_splitter
                        + sections.threads
                        + sections.variables;
                    assert!(
                        (total - h.max(6. * m.tree_row_height + 2. * m.debug_splitter)).abs()
                            < 0.01
                    );
                }
            }
        }
    }
}
