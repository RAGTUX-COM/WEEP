//! The code editor: an [`EditorView`] entity holding a cursor (one or more
//! carets) and a scroll position on a shared [`Document`], and the
//! [`EditorElement`] that lays its visible lines out and paints them,
//! Fleet-style: a gutter of right-aligned line numbers and fold chevrons, the
//! current line washed across the whole width, the caret two pixels wide, a
//! thin scrollbar on the right with marks. Two views on one document (a file
//! in two splits) edit the same buffer; each keeps its own cursor, folds and
//! scroll, which follow the other's edits.
//!
//! Buffer rows map to display rows through a [`DisplayMap`]: a folded block
//! hides its rows, a soft-wrapped line takes several. Text is painted a
//! display row at a time through gpui's shaper; only the rows in view are
//! shaped each frame, so the cost is the viewport, not the file. Inlay
//! hints are in the text the shaper gets, never in the buffer (`inlay`).

mod annotate; // M9: line-end notes, gutter marks, coverage stripes
mod blame; // M10: the blame column in Fleet's form
mod bookmarks; // M12: the toggle, the gutter mark
pub(crate) mod corner; // `weep.editor.corner` "ide": the problem counters at the top right
pub mod debug; // M8: quick evaluate (agent E)
mod embed; // M10: a view hosted at its full height (the merge card's result)
mod expansion; // M9: the macro expansion popup
mod inlay;
mod link_fold; // a Markdown link's address drawn as a mark (`weep.markdown.foldLinks`)
mod markers; // M10: a conflicted file's marker blocks and their chips
mod md_select; // the toolbar over a selection in a Markdown file
mod md_table; // a Markdown table's keys, handles and toolbar (`weep/markdown/...`)
pub mod problems; // M10: the problem cards, their sort and the quick fixes popup
mod read_only; // M10: the read-only card and the big-file empty state
pub mod rename;
pub(crate) mod selection_shape;
pub mod smart;
pub use embed::{follow_in, Embed};
mod snippet;
pub mod spell; // the spellchecker's autocorrect, rows and fixes
mod text_drag; // selected text dragged with the mouse (`weep.editor.dragAndDrop`)
mod vim; // vim mode in the view (`vimEmulationEnabled`; `crate::vim` holds the rest)
mod wheel;
mod wrap_marks; // `weep.editor.softWrapMarks`: the marks at a soft wrap // the wheel's glide (`smoothScrolling`) // M10: snippet sessions (`insert-snippet`, completion snippets)

use crate::actions::*;
use crate::breakpoints::{BreakpointStore, Look};
use crate::debugger::Debugger;
use crate::document::{Document, DocumentEvent, Problem, Severity};
use crate::settings::AppSettings;
use crate::skin::{self, Cell, Skin};
use crate::theme::{
    metrics::{
        CARET_BLINK_MS, EDITOR_SCROLL_MARGIN_BOTTOM_LINES, EDITOR_SCROLL_MARGIN_COLUMNS,
        EDITOR_SCROLL_MARGIN_TOP_LINES, GOTO_PREVIEW_ANCHOR, INLAY_HINT_MAX_CHARS,
    },
    Metrics, Theme,
};
use crate::tooltip::Tooltip;
use gpui::{
    deferred, div, fill, point, prelude::*, px, relative, size, App, Bounds, BoxShadow,
    ClipboardItem, ContentMask, Context, Corners, CursorStyle, DispatchPhase, Element, ElementId,
    ElementInputHandler, Entity, EntityInputHandler, EventEmitter, FocusHandle, Focusable, Font,
    FontFeatures, FontStyle, FontWeight, GlobalElementId, Hitbox, HitboxBehavior, Hsla,
    InspectorElementId, LayoutId, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent,
    Pixels, Point, ScrollEvent, ShapedLine, SharedString, Style, Task, TextAlign, TextRun,
    UTF16Selection, Window,
};
use std::ops::Range;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;
use weep_settings::{CaretShape, LineNumbers, Settings};
use weep_syntax::{enclosing_heads, Fold, Language};
use weep_text::analysis;
use weep_text::{Buffer, Cursor, Edit, Point as TextPoint, Selection};

/// What the view tells the workspace: the document changed under it (so a
/// preview tab is promoted), was saved, or text went to the clipboard.
#[derive(Clone, Debug)]
pub enum EditorEvent {
    Changed,
    Saved,
    Copied(String),
    /// A right click at this window position: the workspace opens the editor menu.
    ContextMenu(Point<Pixels>),
    /// M8: a right click on the breakpoint on `line` of `path` in the gutter:
    /// the workspace opens its menu at `position` (`breakpoints::gutter_menu`).
    BreakpointMenu {
        position: Point<Pixels>,
        path: PathBuf,
        line: usize,
    },
    /// M12: a right click elsewhere in the gutter, on `line` of `path`: the
    /// workspace opens the gutter's menu (Add or Remove Bookmark).
    GutterMenu {
        position: Point<Pixels>,
        path: PathBuf,
        line: usize,
    },
    /// The line-status popup's Diff button: the workspace opens the Changed
    /// Files tab on this file.
    ShowDiff,
    /// A left click on a run icon: `config` is the configuration's index in
    /// run.json, or a source file's icon (`Document::run_icon`).
    /// With the click's Shift and Alt, the workspace opens the icon's menu
    /// with its top-left corner at `anchor`, or runs or debugs it straight away
    /// (`run_popup::gutter_click`; twenty-fourth pass).
    RunIcon {
        config: usize,
        anchor: Point<Pixels>,
        shift: bool,
        alt: bool,
    },
    /// Escape in the editor while an interline view (the inline usages) is
    /// open: the workspace closes it.
    CloseInterline,
    /// M10: the inline rename's Enter, end or settings mark
    /// (`editor/rename.rs`).
    Rename(rename::RenameEvent),
    /// M9: a click on a gutter mark (`annotations::GutterMark`, as
    /// `Document::gutter_marks` gave it), the pointer at `anchor` in the
    /// window: the workspace asks the server what it leads to
    /// (`workspace/smart/marks.rs`).
    GutterMark {
        mark: crate::annotations::GutterMark,
        anchor: Point<Pixels>,
    },
    /// A click on a code vision entry (`editor.showCodeVision`): the lens
    /// above buffer row `row`; the workspace runs its command.
    CodeVision {
        row: usize,
        lens: crate::document::Lens,
    },
    /// M7: what the view asks the workspace to ask the document's language
    /// server. `Completion` after a typed char or `completion`;
    /// `SignatureHelp` after `(` or `show-parameter-info`; `Hover` for the
    /// documentation at a char offset (`show-documentation`, or the pointer
    /// resting there); `GoToDefinition` for a Ctrl+click; `ProblemFixes`
    /// when a problem's card expands; `ApplyProblemFix` on one of its rows;
    /// `ResolveCompletion` for an item's documentation; `Accepted` after a
    /// completion with the item's command, if any.
    Completion {
        explicit: bool,
    },
    SignatureHelp,
    Hover {
        offset: usize,
        mouse: bool,
    },
    GoToDefinition {
        offset: usize,
    },
    ProblemFixes(usize),
    ApplyProblemFix {
        problem: usize,
        fix: usize,
    },
    ResolveCompletion(usize),
    Accepted {
        command: Option<weep_lsp::lsp_types::Command>,
    },
    /// M10 (`editor/problems.rs`): the quick fixes popup asks for the
    /// preview of one of its fixes, or applies one of the fixes at the caret
    /// (a problem's own go through `ApplyProblemFix`); the problems widget's
    /// sliders button asks for its "Sort by" menu at a window point.
    QuickFixPreview {
        source: problems::FixSource,
        item: usize,
    },
    ApplyQuickFix {
        item: usize,
    },
    ProblemsSortMenu {
        at: Point<Pixels>,
    },
    /// Vim mode: what the engine asked that only the workspace can do
    /// (write, close, split, focus, open, go to the declaration;
    /// `workspace/vim.rs`).
    Vim(Vec<weep_vim::Effect>),
}

/// The editor's sizes at the current zoom and settings: `editor.fontSize`,
/// `editor.lineSpacing` and the measured gutter.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TextMetrics {
    pub font_size: f32,
    pub line_height: f32,
    pub gutter_width: f32,
    pub gutter_number_right: f32,
    /// Where the line numbers' column starts (`with_line_count`).
    pub gutter_number_left: f32,
    pub caret_width: f32,
    pub scrollbar_thumb: f32,
    pub scrollbar_thumb_min: f32,
    pub selection_radius: f32,
    pub selection_empty_line_width: f32,
    pub occurrence_inset: f32,
    pub occurrence_radius: f32,
    pub scrollbar_mark_width: f32,
    pub scrollbar_mark_height: f32,
    pub fold_chevron_x: f32,
    pub breakpoint_hint_x: f32,
    pub breakpoint_hint_size: f32,
    /// M8, batch 13: where the current line's wash starts from the island's
    /// edge, and its left corners' radius.
    pub current_line_left: f32,
    pub current_line_radius: f32,
    pub run_icon_x: f32,
    /// M9: a coverage stripe's left edge from the island's and its width
    /// (the right third of the line-status cell on the tui grid).
    pub coverage_x: f32,
    pub coverage_width: f32,
    pub problem_underline: f32,
    pub problem_underline_bottom: f32,
    /// Fleet's spellchecker: a typo's line and how far above the row's bottom it ends.
    pub typo_underline: f32,
    pub typo_underline_bottom: f32,
    pub line_status_x: f32,
    pub line_status_width: f32,
    pub line_status_hover_width: f32,
    pub line_status_active_width: f32,
    pub line_status_hit: f32,
    pub line_status_popup_above: f32,
    pub line_status_popup_left: f32,
    pub line_status_popup_width: f32,
    pub line_status_popup_height: f32,
    /// The blame column (`editor/blame.rs`): its width, where its dates
    /// end and its authors start, all laid out per frame from its text.
    pub blame_width: f32,
    pub blame_date_width: f32,
    pub blame_author_x: f32,
    pub blame_text_x: f32,
    pub blame_author_gap: f32,
    pub blame_text_end: f32,
    pub blame_bar_x: f32,
    pub blame_bar_width: f32,
    pub blame_wash_gap: f32,
    pub icon_size: f32,
    pub folded_mark_cells: f32,
    pub folded_mark_radius: f32,
    /// A code vision row's height, its text's size, its baseline below the
    /// row's top and the gap between two lenses on it (a cell row, the
    /// cell's font and one cell on the tui grid, which paints the text in
    /// its cells as a line's).
    pub code_vision_height: f32,
    pub code_vision_font: f32,
    pub code_vision_baseline: f32,
    pub code_vision_gap: f32,
    /// The rule between two lenses: its top under the row's and its height.
    pub code_vision_separator_top: f32,
    pub code_vision_separator_height: f32,
    /// The pixels beside an inlay hint past its cells (`inlay::Pads`): before
    /// and after a hint of the text before it, after a parameter's name. None
    /// on the tui grid, where a hint is whole cells.
    pub inlay_hint_gap_before: f32,
    pub inlay_hint_gap_after: f32,
    pub inlay_hint_gap_parameter: f32,
    /// A rendered space's dot (Fleet's skin; the tui skin draws `·`).
    pub whitespace_dot: f32,
    pub sticky_shadow: f32,
    pub wrap_indent: f32,
    /// Soft wrap's free width at the text area's right.
    pub wrap_reserve: f32,
    /// The start mark's room before a continuation row's text, already in
    /// `wrap_indent` (`editor/wrap_marks.rs`; none while the marks are off).
    pub wrap_mark: f32,
    pub centered_columns: f32,
    /// The tui skin's cell while that skin is on: the editor then sits on
    /// its grid (`on_grid`), and this is the frame's cached skin.
    pub cell: Option<Cell>,
}

/// The tui gutter, in cells from the left: the run icon (1), the line
/// numbers (`digits`), the line status (1), the fold mark (1) and a space.
const TUI_GUTTER_EXTRA: usize = 4;

/// The gutter's digit columns: the last line number's digits, at least
/// 3 (so a file growing past 99 lines keeps its gutter); none without
/// line numbers (the tui's; Fleet's gutter keeps its width without them).
fn gutter_digits(line_count: usize, numbers: bool) -> usize {
    if !numbers {
        return 0;
    }
    line_count.max(1).to_string().len().max(3)
}

/// `v` on a whole multiple of `pitch` (a row or a column).
/// The run icons of a SQL text attached to a connection: the line each
/// statement starts on with its index in `weep_db::script::split`, the
/// first of a line's statements alone.
fn statement_rows(text: &str, driver: &weep_db::Driver) -> Vec<(usize, usize)> {
    let mut rows: Vec<(usize, usize)> = Vec::new();
    for (ix, statement) in weep_db::script::split(text, driver).iter().enumerate() {
        let empty = statement.text(text).trim().is_empty();
        if !empty && rows.last().is_none_or(|(row, _)| *row != statement.line) {
            rows.push((statement.line, ix));
        }
    }
    rows
}

/// The sideways scroll that shows a caret `caret` px into its line in a
/// text area `view` wide: `prev` while the caret is `margin` inside both
/// edges, else moved only as far as that needs to the right, and to the
/// left as far as that needs or, where the caret shows from there, to the
/// line's start. A view too narrow for the margins gives them up.
pub(crate) fn scroll_x_to_show(prev: f32, caret: f32, view: f32, margin: f32) -> f32 {
    if view <= 0. {
        return prev;
    }
    let margin = margin.min(view / 4.);
    let mut x = prev;
    if caret + margin > x + view {
        x = caret + margin - view;
    }
    if caret - margin < x {
        // Back at the line's start whenever the caret shows from there
        // (Home on an indented line shows its indent too).
        x = if caret + margin <= view {
            0.
        } else {
            caret - margin
        };
    }
    x.max(0.)
}

fn snap_to(v: f32, pitch: f32) -> f32 {
    if pitch <= 0. {
        return v;
    }
    (v / pitch).round() * pitch
}

/// What the tui frame's right edge paints for the view: the scroll bar in
/// rows (offset, visible, total with the overscroll) and its marks as
/// display rows over `rows` display rows, with their colours.
#[derive(Clone, Debug, Default)]
struct TuiBar {
    offset: f32,
    visible: f32,
    total: f32,
    rows: usize,
    marks: Vec<(usize, Hsla)>,
}

/// What the find marks' rows were placed for: the result and the layout.
type SearchMarksKey = (u64, u64);

pub type SearchMatches = Rc<[Range<usize>]>;

/// The `editor.*` settings the view paints by, read once per frame.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ViewOptions {
    active_line: bool,
    /// WEEP's own `weep.editor.currentLineHighlight` `row`: the wash on the
    /// caret's display row alone, not on every row of a soft-wrapped line.
    active_row: bool,
    /// `weep.editor.highlightStyle` is `vscode`: the word at the caret in any
    /// file, the selection's other matches, no line wash under a selection.
    vscode_highlight: bool,
    indent_guides: bool,
    foldings: bool,
    scrollbar_marks: bool,
    /// WEEP's own `weep.editor.proofreadingMarks`: typos and the
    /// proofreader's suggestions among the scroll bar's marks.
    proof_marks: bool,
    /// WEEP's own `weep.markdown.foldLinks`: a Markdown link's address
    /// drawn as a mark (`link_fold`).
    fold_links: bool,
    line_numbers: LineNumbers,
    /// Vim's `relativenumber` without `number`: the caret's row shows `0`.
    caret_number_zero: bool,
    caret_shape: CaretShape,
    caret_blink: bool,
    smooth_caret: bool,
    whitespace: bool,
    /// WEEP's own `weep.editor.whitespaceInSelection`.
    whitespace_in_selection: bool,
    guides: Vec<usize>,
    show_guides: bool,
    soft_wrap: bool,
    wrap_by_guide: bool,
    /// WEEP's own `weep.editor.softWrapMarks` (`editor/wrap_marks.rs`).
    wrap_marks: wrap_marks::WrapMarks,
    sticky_lines: bool,
    sticky_max: usize,
    distraction_free: bool,
    centered: bool,
    font_weight: f32,
    font_features: Vec<String>,
    ligatures: bool,
    indenter: bool,
    camel_humps: bool,
    /// M6: `editor.renderRunInGutter`, `ff.runIconsAfterLineNumbers`,
    /// `editor.markupWithoutSmartMode`, `editor.showFileStatus`,
    /// `editor.showTooltipOnHover`.
    run_in_gutter: bool,
    run_after_numbers: bool,
    markup: bool,
    file_status: bool,
    problem_tooltip: bool,
    /// `weep.editor.underlineTags`: a markup tag's name underlined.
    underline_tags: bool,
    /// M7: `editor.showCodeVision`.
    code_vision: bool,
    /// M7: `editor.showInlayHints`.
    inlay_hints: bool,
    /// M8: `editor.showBreakpoints`.
    show_breakpoints: bool,
    /// M9, WEEP's own: `weep.editor.showInlineProblems`,
    /// `weep.editor.showGutterMarks`, `weep.coverage.showInGutter`.
    inline_problems: bool,
    gutter_marks: bool,
    coverage: bool,
    /// M12: bookmarks (no setting: off only in a hosted view).
    bookmarks: bool,
    /// `editor.alwaysShowVerticalScrollbar`, `editor.alwaysShowHorizontalScrollbar`:
    /// off, a bar shows for a while after a scroll and under the pointer.
    vertical_bar: bool,
    horizontal_bar: bool,
}

/// Whether a file in `language` soft-wraps whatever `editor.softWrapEnabled`
/// says. Fleet 1.48 wraps a Markdown editor with the key unset, false or
/// true, with its preview shown or hidden, and has no key for it (none in its
/// settings list or the Markdown plugin's documentation); plain text and
/// Rust wrap only with the key on (docs/fleet-probe.md, "Leftover gaps:
/// editor-gaps").
fn always_wraps(language: Option<Language>) -> bool {
    language == Some(Language::Markdown)
}

/// A bar shown only after a scroll is drawn again when it starts to go
/// (`scrollbar::BarState::wake_at`).
fn wake_later(editor: &Entity<EditorView>, wake: Option<std::time::Duration>, cx: &mut App) {
    if let Some(wait) = wake {
        let editor = editor.downgrade();
        cx.spawn(async move |cx| {
            cx.background_executor().timer(wait).await;
            let _ = editor.update(cx, |_, cx| cx.notify());
        })
        .detach();
    }
}

impl ViewOptions {
    /// `settings`, with the wrap a file of `language` always has.
    fn for_file(settings: &Settings, language: Option<Language>) -> ViewOptions {
        let mut options = ViewOptions::from(settings);
        options.soft_wrap |= always_wraps(language);
        options
    }

    fn from(settings: &Settings) -> ViewOptions {
        ViewOptions {
            active_line: settings.editor_active_line_highlight_enabled(),
            active_row: settings.weep_editor_current_line_highlight() == "row",
            vscode_highlight: settings.weep_editor_highlight_style() == "vscode",
            indent_guides: settings.editor_show_indent_guides(),
            foldings: settings.editor_show_foldings(),
            scrollbar_marks: settings.editor_show_scrollbar_marks(),
            proof_marks: settings.weep_editor_proofreading_marks(),
            fold_links: settings.weep_markdown_fold_links(),
            line_numbers: settings.editor_line_numbers(),
            caret_number_zero: false,
            caret_shape: settings.editor_caret_shape(),
            caret_blink: settings.editor_caret_blinking_enabled(),
            smooth_caret: settings.editor_caret_smooth_animation(),
            whitespace: settings.editor_render_whitespace(),
            whitespace_in_selection: settings.weep_editor_whitespace_in_selection(),
            guides: settings.editor_guides(),
            show_guides: settings.editor_show_visual_guides(),
            soft_wrap: settings.editor_soft_wrap_enabled(),
            wrap_by_guide: settings.editor_guide_to_soft_wrap_by(),
            wrap_marks: wrap_marks::WrapMarks::from_setting(settings.weep_editor_soft_wrap_marks()),
            sticky_lines: settings.editor_show_sticky_lines(),
            sticky_max: settings.editor_sticky_lines_max_count(),
            distraction_free: settings.editor_distraction_free_mode(),
            centered: settings.editor_center_editor_horizontally(),
            font_weight: settings.editor_font_weight(),
            font_features: settings.editor_font_features(),
            ligatures: settings.editor_ligatures(),
            indenter: settings.enable_indenter(),
            camel_humps: settings.editor_honor_camel_humps(),
            run_in_gutter: settings.editor_render_run_in_gutter(),
            run_after_numbers: settings.ff_run_icons_after_line_numbers(),
            markup: settings.editor_markup_without_smart_mode(),
            file_status: settings.editor_show_file_status(),
            problem_tooltip: settings.editor_show_tooltip_on_hover(),
            underline_tags: settings.weep_editor_underline_tags(),
            code_vision: settings.editor_show_code_vision(),
            inlay_hints: settings.editor_show_inlay_hints(),
            show_breakpoints: settings.editor_show_breakpoints(),
            inline_problems: settings.weep_editor_show_inline_problems(),
            gutter_marks: settings.weep_editor_show_gutter_marks(),
            coverage: settings.weep_coverage_show_in_gutter(),
            bookmarks: true,
            vertical_bar: settings.editor_always_show_vertical_scrollbar(),
            horizontal_bar: settings.editor_always_show_horizontal_scrollbar(),
        }
    }

    /// The editor's font: `editor.fontWeight`, `editor.fontFeatures` and
    /// `editor.ligatures` (off: `calt` and `liga` disabled).
    fn font_features(&self) -> FontFeatures {
        let mut tags: Vec<(String, u32)> =
            self.font_features.iter().map(|t| (t.clone(), 1)).collect();
        if !self.ligatures {
            tags.push(("calt".into(), 0));
            tags.push(("liga".into(), 0));
        }
        FontFeatures(Arc::new(tags))
    }
}

impl TextMetrics {
    pub fn current(cx: &App) -> TextMetrics {
        TextMetrics::zoomed(cx, 1.)
    }

    /// `current` with a split's own zoom of the text (`zoom.rs`); the tui
    /// skin's text is the grid's cell, whatever the zoom.
    pub fn zoomed(cx: &App, zoom: f32) -> TextMetrics {
        let m = cx.global::<Metrics>();
        let (font_size, line_height) = m.editor_text_at(&cx.global::<AppSettings>().settings, zoom);
        let tm = TextMetrics::fleet(m, font_size, line_height);
        if Skin::current(cx) == Skin::Tui {
            tm.on_grid(Cell::current(cx), 3)
        } else {
            tm
        }
    }

    /// The Fleet skin's metrics at `m`'s zoom for this font size and line height.
    fn fleet(m: &Metrics, font_size: f32, line_height: f32) -> TextMetrics {
        TextMetrics {
            font_size,
            line_height,
            gutter_width: m.gutter_width,
            gutter_number_right: m.gutter_number_right,
            gutter_number_left: m.gutter_number_left,
            caret_width: m.caret_width,
            scrollbar_thumb: m.scrollbar_thumb,
            scrollbar_thumb_min: m.scrollbar_thumb_min,
            selection_radius: m.selection_radius,
            selection_empty_line_width: m.selection_empty_line_width,
            occurrence_inset: m.occurrence_inset,
            occurrence_radius: m.occurrence_radius,
            scrollbar_mark_width: m.scrollbar_mark_width,
            scrollbar_mark_height: m.scrollbar_mark_height,
            fold_chevron_x: m.fold_chevron_x,
            breakpoint_hint_x: m.breakpoint_hint_x,
            breakpoint_hint_size: m.breakpoint_hint_size,
            current_line_left: m.current_line_left,
            current_line_radius: m.current_line_radius,
            run_icon_x: m.run_icon_x,
            coverage_x: m.coverage_stripe_x,
            coverage_width: m.coverage_stripe_width,
            problem_underline: m.problem_underline,
            problem_underline_bottom: m.problem_underline_bottom,
            typo_underline: m.typo_underline,
            typo_underline_bottom: m.typo_underline_bottom,
            line_status_x: m.line_status_x,
            line_status_width: m.line_status_width,
            line_status_hover_width: m.line_status_hover_width,
            line_status_active_width: m.line_status_active_width,
            line_status_hit: m.line_status_hit,
            line_status_popup_above: m.line_status_popup_above,
            line_status_popup_left: m.line_status_popup_left,
            line_status_popup_width: m.line_status_popup_width,
            line_status_popup_height: m.line_status_popup_height,
            blame_width: 0.,
            blame_date_width: 0.,
            blame_author_x: 0.,
            blame_text_x: m.blame_text_x,
            blame_author_gap: m.blame_author_gap,
            blame_text_end: m.blame_text_end,
            blame_bar_x: m.blame_bar_x,
            blame_bar_width: m.blame_bar_width,
            blame_wash_gap: m.blame_wash_gap,
            icon_size: m.icon_size,
            folded_mark_cells: m.folded_mark_cells,
            folded_mark_radius: m.folded_mark_radius,
            code_vision_height: m.code_vision_height,
            code_vision_font: m.code_vision_font,
            code_vision_baseline: m.code_vision_baseline,
            code_vision_gap: m.code_vision_gap,
            code_vision_separator_top: m.code_vision_separator_top,
            code_vision_separator_height: m.code_vision_separator_height,
            inlay_hint_gap_before: m.inlay_hint_gap_before,
            inlay_hint_gap_after: m.inlay_hint_gap_after,
            inlay_hint_gap_parameter: m.inlay_hint_gap_parameter,
            whitespace_dot: m.whitespace_dot,
            sticky_shadow: m.sticky_shadow,
            wrap_indent: m.wrap_indent,
            wrap_reserve: m.wrap_reserve,
            wrap_mark: 0.,
            centered_columns: m.centered_columns,
            cell: None,
        }
    }

    /// The tui gutter for `digits` line-number columns (from the line
    /// count, `gutter_digits`); the Fleet metrics are left as they are.
    pub fn with_digits(self, digits: usize) -> TextMetrics {
        match self.cell {
            Some(cell) => self.on_grid(cell, digits),
            None => self,
        }
    }

    /// Fleet's gutter for `digits` columns of `advance` (a space's width in
    /// the editor font): the numbers' column starts `gutter_number_left` in,
    /// and when it reaches past `gutter_number_right` it moves the numbers'
    /// right edge, the fold chevron and the text right by as much.
    pub fn with_number_column(mut self, digits: usize, advance: f32) -> TextMetrics {
        let right = self.gutter_number_left + digits as f32 * advance;
        let shift = (right - self.gutter_number_right).max(0.);
        self.gutter_number_right += shift;
        self.fold_chevron_x += shift;
        self.coverage_x += shift;
        self.gutter_width += shift;
        self
    }

    /// The editor on the tui skin's grid: the line height is a cell's,
    /// the gutter's parts are whole cells (`TUI_GUTTER_EXTRA`), and boxes
    /// have no radius or inset. Idempotent, so it may run twice a frame.
    fn on_grid(mut self, cell: Cell, digits: usize) -> TextMetrics {
        let w = cell.w;
        let col = |n: usize| n as f32 * w;
        self.font_size = cell.font_size;
        self.line_height = cell.h;
        self.run_icon_x = 0.;
        self.breakpoint_hint_x = 0.;
        self.breakpoint_hint_size = w;
        self.gutter_number_right = col(1 + digits);
        self.line_status_x = col(1 + digits);
        self.line_status_width = w / 3.;
        self.line_status_hover_width = w;
        self.line_status_active_width = w;
        self.line_status_hit = 0.;
        self.coverage_x = col(1 + digits) + w * 2. / 3.;
        self.coverage_width = w / 3.;
        self.fold_chevron_x = col(2 + digits);
        self.gutter_width = col(digits + TUI_GUTTER_EXTRA);
        self.icon_size = w;
        self.scrollbar_thumb = 0.;
        self.scrollbar_thumb_min = cell.h;
        self.selection_radius = 0.;
        self.current_line_left = 0.;
        self.current_line_radius = 0.;
        self.selection_empty_line_width = w;
        self.occurrence_inset = 0.;
        self.occurrence_radius = 0.;
        self.folded_mark_cells = 1.;
        self.folded_mark_radius = 0.;
        self.code_vision_height = cell.h;
        self.code_vision_font = cell.font_size;
        // Two entries a blank cell, a cell with the separator's line
        // through its centre and a blank cell apart (Fleet's rule between
        // two lenses, as the Query Output's tabs part theirs).
        self.code_vision_gap = w * 3.;
        self.inlay_hint_gap_before = 0.;
        self.inlay_hint_gap_after = 0.;
        self.inlay_hint_gap_parameter = 0.;
        self.sticky_shadow = 0.;
        self.wrap_indent = snap_to(self.wrap_indent, w);
        self.wrap_reserve = 0.;
        self.blame_text_x = 0.;
        self.blame_author_gap = 0.;
        self.blame_text_end = 0.;
        self.blame_bar_x = 0.;
        self.blame_bar_width = 0.;
        self.cell = Some(cell);
        self
    }
}

// ---- the display map ---------------------------------------------------------

/// A block this view has folded: its head row keeps the text around `inner`
/// (char offsets), the rows after it up to `end_row` are hidden.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Folded {
    start_row: usize,
    end_row: usize,
    inner: Range<usize>,
}

impl Folded {
    fn from_fold(fold: &Fold, buffer: &Buffer) -> Folded {
        Folded {
            start_row: fold.start_row,
            end_row: fold.end_row,
            inner: buffer.byte_to_char(fold.inner.start)..buffer.byte_to_char(fold.inner.end),
        }
    }
}

/// The height an interline view wants at the current zoom (its display rows
/// are the nearest whole number of them).
pub type InterlineHeight = fn(&Metrics) -> f32;

/// Per buffer row: where it starts in display rows and how its characters
/// split into wrapped segments.
#[derive(Clone, Debug, Default)]
struct RowInfo {
    /// The first display row of the row's text; a code vision row, when
    /// the row has one, is the display row before it.
    display_start: usize,
    /// The char column each segment starts at; `[0]` for an unwrapped row.
    /// Empty for a hidden row.
    segments: Vec<usize>,
    /// Display rows after the segments that show no text: an interline
    /// block (Fleet's inline usages) lies over them.
    block: usize,
    /// The row's own indent in columns, which its continuation rows keep
    /// under soft wrap (0 where it does not wrap).
    indent: usize,
}

/// A tag name's underline: its thickness, and how far above a problem
/// underline's place it lies, nearer the letters (estimates after
/// RustRover, the owner's eye of 2026-12-21; at zoom 1).
const TAG_UNDERLINE: f32 = 1.5;
const TAG_UNDERLINE_RISE: f32 = 1.5;

/// Whether a highlight key is a markup tag's name (HTML's, a custom
/// element's, JSX's): what `weep.editor.underlineTags` underlines, with a
/// line of the editor's own under the name's letters alone
/// (`BoxKind::Tag`; a text run's underline is a hair and runs wide).
fn is_tag_key(key: &str) -> bool {
    // Fleet's keys, as the spans carry them: `tagName.html` and
    // `tagName.custom.html` (the brackets are `tag.html`).
    key.split('+')
        .any(|k| k == "tagName" || k.starts_with("tagName."))
}

/// The columns a wrapped row's continuations are indented by: the line's
/// leading blanks (a tab to its stop), so the pieces stay under their line
/// (the IDEs' "use original line's indent for wrapped parts"), and never
/// more than half the wrap width, which keeps room for the text.
fn wrap_indent_cols(line: &str, tab_width: usize, cols: usize) -> usize {
    let mut column = 0;
    for c in line.chars() {
        match c {
            ' ' => column += 1,
            '\t' => column += tab_width.max(1) - column % tab_width.max(1),
            _ => break,
        }
    }
    column.min(cols / 2)
}

/// Buffer rows to display rows: folded blocks collapse to their head, a
/// soft-wrapped line takes one display row per segment, and a row with
/// code vision gets a short display row above it.
///
/// Display rows are `lh` tall except the code vision rows (`lens_h`), so
/// a row's place is [`DisplayMap::top`] and the row under a point
/// [`DisplayMap::row_at`]; rows past the end (the overscroll) are `lh`.
#[derive(Clone, Debug, Default)]
struct DisplayMap {
    version: Option<u64>,
    wrap_cols: Option<usize>,
    folds: Vec<Folded>,
    /// Interline blocks: (buffer row, display rows) after that row.
    blocks: Vec<(usize, usize)>,
    /// Buffer rows with code vision above them (sorted).
    lenses: Vec<usize>,
    /// The inlay hints, and what they were laid out for: the document's
    /// generation, the buffer's version, the wrap width and the pixel gaps
    /// (`inlay::Pads`, as bits) (none: off).
    hints: inlay::Hints,
    hints_for: Option<(u64, u64, Option<usize>, [u32; 4])>,
    /// The link addresses drawn folded (`link_fold`), and those the last
    /// wraps were made with.
    hidden: link_fold::Hidden,
    wrapped_hidden: link_fold::Hidden,
    rows: Rc<Vec<RowInfo>>,
    /// Counts the rebuilds: what is kept per layout of the rows (the find
    /// matches' scrollbar marks) is kept per generation.
    generation: u64,
    /// What the rows' wraps were made for: the buffer version, the wrap
    /// width, the tab width and the hints; a rebuild keeps the wraps of
    /// the rows no edit since touched.
    wrapped: Option<(u64, Option<usize>, usize, inlay::Hints)>,
    /// The display rows that are code vision rows (sorted).
    lens_rows: Vec<usize>,
    total: usize,
    /// A text row's height and a code vision row's, in pixels.
    lh: f32,
    lens_h: f32,
    /// Vim mode is on: the empty row after a final line break is no row
    /// (`weep_vim::last_row`), so it is hidden, as Vim shows the text.
    vim_rows: bool,
    /// Buffer rows that never soft-wrap (sorted): a Markdown table's,
    /// drawn with its cells lined up (`md_table::with_pads`).
    no_wrap: Vec<usize>,
    /// The rows the last wraps left whole.
    wrapped_no_wrap: Vec<usize>,
    /// With soft wrap: the widest row left whole, in columns, when it is
    /// wider than the wrap width (the view then scrolls sideways to it);
    /// else 0.
    wide_cols: usize,
}

/// Where a line breaks when soft-wrapped at `cols` display columns: a blank
/// that would cross the limit starts the next row; any other character breaks
/// after the last blank on the row, else hard at the limit (`line` is the row's
/// text with tabs expanded, as the shaper sees it). Fleet's rule, from the
/// sixteenth pass's `wrap` scene: at 104 columns `col001 … col015` filled the
/// first row exactly and the second began with the space before `col016`.
/// `hints` is what each char has beside it on its row, in columns
/// (`inlay::cells_by_char`; empty: nothing).
/// A continuation row starts `indent` columns in, so it holds that many less.
/// `hidden` is the row's folded link addresses: each a mark's one column.
fn wrap_points(
    line: &str,
    tab_width: usize,
    cols: usize,
    hints: &[usize],
    indent: usize,
    hidden: &[link_fold::Fold],
) -> Vec<usize> {
    let cols = cols.max(1);
    let indent = indent.min(cols - 1);
    let mut starts = vec![0];
    let mut seg_start_char = 0;
    let mut column = 0;
    let mut hinted = 0;
    let mut last_blank: Option<usize> = None;
    let mut past_indent = false;
    let chars: Vec<char> = line.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        // A folded address is its mark and nothing more.
        let c = match link_fold::fold_at(hidden, i) {
            Some(fold) if fold.start == i => link_fold::MARK,
            Some(_) => {
                i += 1;
                continue;
            }
            None => chars[i],
        };
        let width = if c == '\t' {
            tab_width - column % tab_width
        } else {
            1
        };
        let beside = hints.get(i).copied().unwrap_or(0);
        if column + hinted + width + beside > cols && i > seg_start_char {
            let at = match last_blank {
                _ if c == ' ' || c == '\t' => i,
                Some(b) if b > seg_start_char => b + 1,
                _ => i,
            };
            starts.push(at);
            seg_start_char = at;
            column = indent;
            hinted = 0;
            last_blank = None;
            i = at;
            continue;
        }
        // The line's own indent is no place to break: a row of blanks
        // alone would head a long word.
        if c != ' ' && c != '\t' {
            past_indent = true;
        } else if past_indent {
            last_blank = Some(i);
        }
        column += width;
        hinted += beside;
        i += 1;
    }
    starts
}

/// The rows a run of edits left as they were: those before the first
/// edited row keep their index, those after the last move by the change
/// in the number of rows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct UnchangedRows {
    /// The first row (of the new text) an edit touched.
    first: usize,
    /// The last row of the new text an edit touched.
    last: usize,
    /// Rows now less rows then.
    shift: isize,
}

impl UnchangedRows {
    /// For `edits` (oldest first) that made `buffer`'s text out of one of
    /// `old_rows` rows. The text before the earliest place any edit
    /// touched, and after the latest, is the same in both texts.
    fn new(edits: &[Edit], buffer: &Buffer, old_rows: usize) -> Option<UnchangedRows> {
        let len = buffer.len_chars();
        let mut head = len;
        let mut tail = len;
        // The text's length after each edit, last to first.
        let mut after = len;
        for e in edits.iter().rev() {
            head = head.min(e.offset);
            tail = tail.min(after.checked_sub(e.offset + e.new_len)?);
            after = after + e.old_len - e.new_len;
        }
        let first = buffer.offset_to_point(head.min(len)).row;
        let last = buffer.offset_to_point(len - tail.min(len)).row;
        let shift = buffer.line_count() as isize - old_rows as isize;
        Some(UnchangedRows { first, last, shift })
    }

    /// The old text's row that new row `row` is, when no edit touched it.
    fn old_row(&self, row: usize) -> Option<usize> {
        if row < self.first {
            Some(row)
        } else if row > self.last {
            usize::try_from(row as isize - self.shift).ok()
        } else {
            None
        }
    }
}

impl DisplayMap {
    /// Folds move with the text: keeps the ones still spanning rows.
    fn move_folds(&mut self, buffer: &Buffer) {
        let Some(old) = self.version else {
            return;
        };
        if let Some(edits) = buffer.edits_since(old) {
            for fold in &mut self.folds {
                for edit in &edits {
                    fold.inner = edit.adjust(fold.inner.start)..edit.adjust(fold.inner.end);
                }
            }
        } else {
            self.folds.clear();
        }
        let len = buffer.len_chars();
        for fold in &mut self.folds {
            fold.inner.start = fold.inner.start.min(len);
            fold.inner.end = fold.inner.end.min(len);
            fold.start_row = buffer.offset_to_point(fold.inner.start).row;
            fold.end_row = buffer.offset_to_point(fold.inner.end).row;
        }
        self.folds
            .retain(|f| f.end_row > f.start_row && !f.inner.is_empty());
        self.folds.sort_by_key(|f| f.start_row);
        self.folds.dedup_by_key(|f| f.start_row);
    }

    fn rebuild(&mut self, buffer: &Buffer, wrap_cols: Option<usize>) {
        let line_count = buffer.line_count();
        // The rows left whole changed (a table came, went or moved): every
        // row is wrapped afresh.
        let unchanged = if self.no_wrap == self.wrapped_no_wrap {
            self.unchanged_rows(buffer, wrap_cols)
        } else {
            None
        };
        let mut wide_cols = 0;
        let mut old_rows = Rc::unwrap_or_clone(std::mem::take(&mut self.rows));
        let old_hints = self.wrapped.take().map(|(_, _, _, hints)| hints);
        let old_hidden = std::mem::take(&mut self.wrapped_hidden);
        let mut rows = Vec::with_capacity(line_count);
        let mut next = 0;
        let mut fold_ix = 0;
        let mut hidden_until: Option<usize> = None;
        let folds = &self.folds;
        let blocks = &self.blocks;
        let mut lens_ix = 0;
        let mut lens_rows = Vec::new();
        // Vim has no row after a final line break.
        let shown_rows = if self.vim_rows {
            weep_vim::motion::last_row(buffer) + 1
        } else {
            line_count
        };
        for row in 0..line_count {
            if row >= shown_rows || hidden_until.is_some_and(|end| row <= end) {
                rows.push(RowInfo {
                    display_start: next,
                    segments: Vec::new(),
                    block: 0,
                    indent: 0,
                });
                continue;
            }
            hidden_until = None;
            while fold_ix < folds.len() && folds[fold_ix].start_row < row {
                fold_ix += 1;
            }
            if fold_ix < folds.len() && folds[fold_ix].start_row == row {
                hidden_until = Some(folds[fold_ix].end_row);
            }
            let mut indent = 0;
            let segments = match wrap_cols {
                Some(cols) if self.no_wrap.binary_search(&row).is_ok() => {
                    let len = buffer.line_len(row);
                    let beside: usize = match self.hints.row(row) {
                        [] => 0,
                        hints => inlay::cells_by_char(hints, len).iter().sum(),
                    };
                    if len + beside > cols {
                        wide_cols = wide_cols.max(len + beside);
                    }
                    vec![0]
                }
                Some(cols) if hidden_until.is_none() => {
                    // The old row's wrap when its text and hints are the same.
                    let kept = unchanged
                        .as_ref()
                        .and_then(|u| u.old_row(row))
                        .and_then(|old| {
                            let info = old_rows.get_mut(old)?;
                            if info.segments.is_empty() {
                                return None;
                            }
                            let before = old_hints.as_ref().map_or(&[][..], |h| h.row(old));
                            let now = self.hints.row(row);
                            let same = (before.is_empty() && now.is_empty()) || {
                                let len = buffer.line_len(row);
                                inlay::cells_by_char(before, len) == inlay::cells_by_char(now, len)
                            };
                            let same = same
                                && link_fold::same_columns(
                                    old_hidden.row(old),
                                    self.hidden.row(row),
                                );
                            same.then(|| (std::mem::take(&mut info.segments), info.indent))
                        });
                    let (segments, kept_indent) = kept.unwrap_or_else(|| {
                        let line = buffer.line(row);
                        let hints = match self.hints.row(row) {
                            [] => Vec::new(),
                            hints => inlay::cells_by_char(hints, line.chars().count()),
                        };
                        let indent = wrap_indent_cols(&line, buffer.indent.width, cols);
                        (
                            wrap_points(
                                &line,
                                buffer.indent.width,
                                cols,
                                &hints,
                                indent,
                                self.hidden.row(row),
                            ),
                            indent,
                        )
                    });
                    indent = kept_indent;
                    segments
                }
                _ => vec![0],
            };
            let block = blocks
                .iter()
                .find(|(r, _)| *r == row)
                .map_or(0, |(_, n)| *n);
            while lens_ix < self.lenses.len() && self.lenses[lens_ix] < row {
                lens_ix += 1;
            }
            if self.lenses.get(lens_ix) == Some(&row) {
                lens_rows.push(next);
                next += 1;
            }
            rows.push(RowInfo {
                display_start: next,
                block,
                segments,
                indent,
            });
            let info = rows.last().expect("pushed");
            next += info.segments.len() + info.block;
        }
        self.rows = Rc::new(rows);
        self.lens_rows = lens_rows;
        self.total = next;
        self.generation += 1;
        self.version = Some(buffer.version());
        self.wrap_cols = wrap_cols;
        self.wide_cols = wide_cols;
        self.wrapped_no_wrap = self.no_wrap.clone();
        self.wrapped_hidden = self.hidden.clone();
        self.wrapped = Some((
            buffer.version(),
            wrap_cols,
            buffer.indent.width,
            self.hints.clone(),
        ));
    }

    /// Which rows of the last wrap still hold the same text, when the
    /// wraps were made at this width and tab width and the edit log
    /// reaches back to them.
    fn unchanged_rows(&self, buffer: &Buffer, wrap_cols: Option<usize>) -> Option<UnchangedRows> {
        let (version, cols, tab, _) = self.wrapped.as_ref()?;
        if *cols != wrap_cols || *tab != buffer.indent.width || wrap_cols.is_none() {
            return None;
        }
        let edits = buffer.edits_since(*version)?;
        UnchangedRows::new(&edits, buffer, self.rows.len())
    }

    /// The columns `row`'s continuation rows are indented by.
    fn wrap_indent(&self, row: usize) -> usize {
        self.rows.get(row).map_or(0, |r| r.indent)
    }

    fn is_identity(&self) -> bool {
        self.folds.is_empty()
            && self.wrap_cols.is_none()
            && self.blocks.is_empty()
            && self.lens_rows.is_empty()
            && !self.vim_rows
    }

    /// Whether display row `d` shows no text: one of an interline block's
    /// rows or a code vision row.
    fn is_gap(&self, d: usize) -> bool {
        if self.is_lens(d) {
            return true;
        }
        if self.blocks.is_empty() || d >= self.total {
            return false;
        }
        let (row, _) = self.at(d);
        let r = &self.rows[row];
        d >= r.display_start + r.segments.len()
    }

    /// Whether display row `d` is a code vision row.
    fn is_lens(&self, d: usize) -> bool {
        self.lens_rows.binary_search(&d).is_ok()
    }

    /// The buffer row whose code vision row is display row `d`.
    fn lens_at(&self, d: usize) -> Option<usize> {
        if !self.is_lens(d) {
            return None;
        }
        let row = self.rows.partition_point(|r| r.display_start <= d);
        (row < self.rows.len()).then_some(row)
    }

    /// The code vision row above buffer row `row`, when it has one.
    fn lens_row(&self, row: usize) -> Option<usize> {
        let d = self.rows.get(row)?.display_start.checked_sub(1)?;
        self.is_lens(d).then_some(d)
    }

    /// The top of display row `d`, from the top of the first.
    fn top(&self, d: usize) -> Pixels {
        let short = self.lens_rows.partition_point(|l| *l < d);
        px(d as f32 * self.lh - short as f32 * (self.lh - self.lens_h))
    }

    /// Display row `d`'s height.
    fn height(&self, d: usize) -> Pixels {
        px(if self.is_lens(d) {
            self.lens_h
        } else {
            self.lh
        })
    }

    fn visible_rows(
        &self,
        scroll: Pixels,
        bounds: Bounds<Pixels>,
        clip: Bounds<Pixels>,
    ) -> Range<usize> {
        if !bounds.intersects(&clip) {
            return 0..0;
        }
        let top = bounds.top().max(clip.top()) - bounds.top();
        let bottom = bounds.bottom().min(clip.bottom()) - bounds.top();
        self.row_at(scroll + top).min(self.total)
            ..(self.row_at(scroll + bottom) + 1).min(self.total)
    }

    /// The display row under `y` (from the top of the first); rows past the
    /// end continue at the text's height.
    fn row_at(&self, y: Pixels) -> usize {
        let y = f32::from(y).max(0.);
        if self.lh <= 0. {
            return 0;
        }
        if self.lens_rows.is_empty() || self.lens_h == self.lh {
            return (y / self.lh).floor() as usize;
        }
        // The rows are no taller than `lh`, so the answer is at least
        // `y / lh`; and no shorter than the shortest row.
        let shortest = self.lh.min(self.lens_h).max(0.5);
        let mut lo = (y / self.lh).floor() as usize;
        let mut hi = (y / shortest).floor() as usize + 1;
        while lo + 1 < hi {
            let mid = (lo + hi) / 2;
            if f32::from(self.top(mid)) <= y {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        lo
    }

    /// The first display row of the block after buffer row `row`.
    fn block_start(&self, row: usize) -> Option<usize> {
        self.rows
            .get(row)
            .filter(|r| r.block > 0)
            .map(|r| r.display_start + r.segments.len())
    }

    fn is_hidden(&self, row: usize) -> bool {
        self.rows.get(row).is_some_and(|r| r.segments.is_empty())
    }

    /// The segment of `row` holding `column`.
    fn segment_of(&self, row: usize, column: usize) -> usize {
        match self.rows.get(row) {
            Some(r) if !r.segments.is_empty() => r
                .segments
                .partition_point(|s| *s <= column)
                .saturating_sub(1),
            _ => 0,
        }
    }

    /// Whether lines wrap in it.
    fn wraps(&self) -> bool {
        self.wrap_cols.is_some()
    }

    fn display_row(&self, row: usize, column: usize) -> usize {
        match self.rows.get(row) {
            Some(r) => r.display_start + self.segment_of(row, column),
            None => self.total,
        }
    }

    /// The buffer row and segment shown at display row `d`.
    fn at(&self, d: usize) -> (usize, usize) {
        if self.rows.is_empty() {
            return (0, 0);
        }
        let d = d.min(self.total.saturating_sub(1));
        let ix = self
            .rows
            .partition_point(|r| r.display_start <= d)
            .saturating_sub(1);
        // Hidden rows share the start of the row after them; back up to the
        // visible row that owns `d`.
        let mut row = ix;
        while row > 0 && self.rows[row].segments.is_empty() {
            row -= 1;
        }
        let seg = d
            .saturating_sub(self.rows[row].display_start)
            .min(self.rows[row].segments.len().saturating_sub(1));
        (row, seg)
    }

    /// What the view's top edge at scroll `y` shows, in the text's terms, so
    /// a rebuild with another wrap width can put the same text there.
    fn top_anchor(&self, y: Pixels) -> TopAnchor {
        let d = self.row_at(y);
        let into = y - self.top(d);
        if let Some(row) = self.lens_at(d) {
            return TopAnchor {
                row,
                column: 0,
                lens: true,
                below: 0,
                into,
            };
        }
        let (row, seg) = self.at(d);
        let column = self
            .rows
            .get(row)
            .and_then(|r| r.segments.get(seg))
            .copied()
            .unwrap_or(0);
        // Past the row's own segments: in the block after it.
        let below = d.saturating_sub(self.display_row(row, column));
        TopAnchor {
            row,
            column,
            lens: false,
            below,
            into,
        }
    }

    /// The scroll that shows `anchor` at the view's top in this map.
    fn scroll_to_anchor(&self, anchor: &TopAnchor) -> Pixels {
        let text = self.display_row(anchor.row, anchor.column);
        let d = match self.lens_row(anchor.row) {
            Some(lens) if anchor.lens => lens,
            _ => (text + anchor.below).min(self.total.saturating_sub(1)),
        };
        self.top(d) + anchor.into.min(self.height(d))
    }

    /// The char columns a segment spans.
    fn segment_range(&self, buffer: &Buffer, row: usize, seg: usize) -> Range<usize> {
        let info = &self.rows[row];
        let start = info.segments.get(seg).copied().unwrap_or(0);
        let end = info
            .segments
            .get(seg + 1)
            .copied()
            .unwrap_or_else(|| buffer.line_len(row));
        start..end
    }

    fn fold_at_head(&self, row: usize) -> Option<&Folded> {
        self.folds.iter().find(|f| f.start_row == row)
    }
}

/// The text at the view's top edge (`DisplayMap::top_anchor`).
#[derive(Clone, Copy, Debug, PartialEq)]
struct TopAnchor {
    row: usize,
    /// The first column of the row's segment at the top.
    column: usize,
    /// The row's code vision row is at the top, not its text.
    lens: bool,
    /// Display rows below the segment: into the block after the row.
    below: usize,
    /// How far the top edge is into that display row.
    into: Pixels,
}

// ---- the view ------------------------------------------------------------------

pub struct EditorView {
    pub document: Entity<Document>,
    /// This view's carets and selections on the document.
    pub cursor: Cursor,
    /// Scroll offsets in pixels; `scroll_y` is over display rows.
    scroll_y: Pixels,
    scroll_x: Pixels,
    /// The bounds the text area last painted into, for page sizes and hit tests.
    last_bounds: Bounds<Pixels>,
    page_height: Pixels,
    /// The sizes the last frame painted with (zoom and settings).
    tm: TextMetrics,
    /// The split's own zoom of the text (`zoom.rs`), 1 for none: the font
    /// and its line, on top of the window's zoom.
    text_zoom: f32,
    options: ViewOptions,
    focus_handle: FocusHandle,
    dragging: bool,
    /// A press on selected text and the drag it became (`editor/text_drag.rs`).
    text_drag: Option<text_drag::TextDrag>,
    marked: Option<Range<usize>>,
    /// The find bar's matches, when one is open on this view.
    search: Option<SearchMatches>,
    /// Counts the find bar's results set here, and the display rows of
    /// their scrollbar marks for a result and a layout of the rows (a
    /// one-letter query has tens of thousands of matches in a long file:
    /// 16 ms a frame to place them).
    search_generation: u64,
    search_marks: Option<(SearchMarksKey, Rc<Vec<usize>>)>,
    /// The identifier at the caret and where else it occurs, for the buffer
    /// version and word it was computed for.
    occurrences: Option<(u64, String, Vec<Range<usize>>)>,
    /// The selection's text and its other matches (VS Code's selection
    /// highlight), for the buffer version and selections they were found for.
    #[allow(clippy::type_complexity)] // a version and two range lists, named above
    selection_matches: Option<(u64, Vec<Range<usize>>, Vec<Range<usize>>)>,
    map: DisplayMap,
    /// A view laid between two lines (`set_interline`): the buffer row it
    /// follows, the display rows it takes, and the view.
    interline: Option<(usize, InterlineHeight, gpui::AnyView)>,
    /// What the cursor's goal columns count.
    goals: inlay::Goals,
    /// `expand-selection` steps, so `shrink-selection` retraces them.
    expand_history: Vec<Selection>,
    expand_last: Option<Selection>,
    /// The pointer is over the gutter: fold chevrons show.
    gutter_hovered: bool,
    hovered_row: Option<usize>,
    /// M8: the breakpoint whose menu a right click opened; its tooltip stays
    /// away until the pointer leaves its spot, so it never covers the menu.
    breakpoint_menu_row: Option<usize>,
    /// Code vision: each entry the last frame laid out (the buffer row it
    /// is above, its index there, its span from the text's left at no
    /// scroll), and the one under the pointer.
    lens_boxes: Vec<(usize, usize, Range<Pixels>)>,
    lens_hovered: Option<(usize, usize)>,
    /// The rows with inlay hints as the last frame drew them.
    hinted_rows: Vec<inlay::HintedRow>,
    /// The git line-status bar under the pointer, and the one whose popup
    /// (↓ ↑ Revert Diff ×) is open, as indices into the document's hunks.
    status_hovered: Option<usize>,
    status_popup: Option<usize>,
    /// `git/toggle-blame`: one entry per line of the file on disk, shown in
    /// a column at the island's left while set.
    blame: Option<Vec<weep_git::BlameLine>>,
    /// The caret's blink: shown, and the epoch of the running timer.
    caret_visible: bool,
    blink_epoch: u64,
    blink_task: Option<Task<()>>,
    /// Where the sticky lines were last painted, for clicks on them.
    sticky_rows: Vec<usize>,
    /// One space's measured advance (the wrap width and the guides use it).
    space_px: Pixels,
    /// A preview (the Goto panel's): no edit changes the buffer.
    pub read_only: bool,
    /// M10: Fleet's read-only card is up, shown when the caret was here
    /// (`editor/read_only.rs`); it goes when the caret moves.
    read_only_hint: Option<usize>,
    /// Paints the caret's line in this colour instead of the current line's
    /// (the inline usages' preview washes the usage's line).
    pub line_wash: Option<Hsla>,
    /// No status badge and no scroll bar marks: a preview inside another
    /// surface (the inline usages').
    pub bare: bool,
    /// Goto has a numbers-only gutter and places the target above centre.
    goto_preview: bool,
    /// `toggle-soft-wrap`: this view's soft wrap over the settings' (Fleet's
    /// "in Current Editor"), until the view closes.
    soft_wrap_override: Option<bool>,
    /// `goto` asked to centre before the view had a size: centred on the
    /// first layout.
    center_pending: bool,
    /// The caret moved: the next frame scrolls sideways to show it (the
    /// caret's x is known only from a shaped line, so in prepaint).
    reveal_x: bool,
    /// M6: the rows of run.json's configurations (row, index) for
    /// the gutter's run icons, per buffer version.
    run_rows: Option<(u64, Vec<(usize, usize)>)>,
    /// A SQL file attached to a connection of this driver: a run icon per
    /// statement (`workspace/console.rs`), the index the statement's in
    /// `weep_db::script::split`.
    sql_driver: Option<weep_db::Driver>,
    /// The problems widget is open; the problem whose card is expanded.
    pub problems_open: bool,
    /// `weep.editor.corner` "ide": the pointer on the counters, on their
    /// popup, and what the popup has open (`editor/corner.rs`).
    corner_hover: (bool, bool),
    corner_menu: Option<corner::Menu>,
    /// The popup shows: from the pointer's coming onto the counters until a
    /// moment after it has left both them and the popup.
    corner_open: bool,
    problem_expanded: Option<usize>,
    /// The problem under the pointer, where the pointer is, and whether the
    /// hover delay has passed (`editor.showTooltipOnHover`).
    problem_hovered: Option<usize>,
    /// Fleet's spellchecker: the typo under the pointer (where no problem
    /// is), its card shown by the same delay.
    typo_hovered: Option<Range<usize>>,
    hover_position: Point<Pixels>,
    problem_tooltip_shown: bool,
    hover_epoch: u64,
    hover_task: Option<Task<()>>,
    /// M7: Smart Mode's popups (completion, parameter info, documentation)
    /// and what the workspace told the view about its server.
    smart: smart::SmartState,
    /// The tui skin: the wheel's remainder short of a whole row or column,
    /// the scroll bar and its marks for the frame's right edge, a drag on
    /// it, the problem counts the frame's badge shows (errors, warnings,
    /// all) and the pointer over the blame column.
    scroll_rest: Point<Pixels>,
    /// A wheel notch's glide under way (`editor/wheel.rs`).
    wheel: Option<wheel::WheelGlide>,
    tui_bar: TuiBar,
    tui_bar_drag: bool,
    /// The Fleet skin's scroll bar: its drag and fades (`scrollbar.rs`), and
    /// whether the pointer is on it.
    bar: crate::scrollbar::BarState,
    bar_hovered: bool,
    /// The pointer is over the view: a bar that follows it
    /// (`weep.scrollbar.thumb` `vscode`) is drawn again when this changes.
    pointer_over: bool,
    /// The pointer is on a fold chevron: it is the hand there, as the
    /// IDEs' is on what the gutter lets one click.
    chevron_hovered: bool,
    /// Where the bar's track starts below the view's top: under the "ide"
    /// corner's row, which ends over the bar's column (`corner::track_top`),
    /// else 0. Set as the corner renders, read by the bar's paint and pointer.
    bar_top: Pixels,
    /// The bar along the view's bottom, there while a line is longer than
    /// the text area (never with soft wrap): its drag and fades, whether
    /// the pointer is on it, and the longest line's chars at a buffer
    /// version (counted once an edit).
    hbar: crate::scrollbar::BarState,
    hbar_hovered: bool,
    longest: Option<(u64, usize)>,
    badge: (usize, usize, usize),
    blame_hovered: bool,
    /// How far below the editor's top the status badge sits: under the find
    /// bar's band while the bar is open (`FindBar`).
    status_top: Pixels,
    /// A Markdown preview to the right of this editor, as wide as it, with
    /// this gap between: Fleet's status badge (and the problems widget it
    /// opens) sits at the preview's top right then (`workspace/markdown.rs`).
    status_beside: std::cell::Cell<Option<Pixels>>,
    /// `editor.caretSmoothAnimation`: the caret's glide to where it went,
    /// in the text's own coordinates (x in the row, y from the first line).
    caret_glide: Option<Glide>,
    /// The room the find bar adds above the first line while it is open
    /// (Fleet's 52, 86 with the replace row): the view may scroll this far
    /// above the text, and the bar covers that much of the view's top.
    top_inset: Pixels,
    /// M8: the active debug session, observed for its execution point.
    debug_watch: Option<gpui::Subscription>,
    /// M7: the inline rename, while its field is open here.
    rename: Option<rename::Renaming>,
    /// M9: the macro expansion on show (`editor/expansion.rs`).
    macro_expansion: Option<expansion::Expansion>,
    /// M9: the gutter marks as last laid out, by buffer row (rows with a
    /// run icon have none), for clicks and tooltips.
    gutter_marks: Vec<(usize, crate::annotations::GutterMark)>,
    /// M10: the snippet session running in this view (`editor/snippet.rs`).
    snippet: Option<weep_text::Session>,
    /// M10: the snippets for this view's file, read once per path.
    snippet_defs: Option<(Option<PathBuf>, std::rc::Rc<Vec<weep_settings::SnippetDef>>)>,
    /// M10: hosted inside another surface (`editor/embed.rs`).
    embed: Option<Embed>,
    /// A hosted view's caret row to bring into view, in window
    /// coordinates: the host scrolls (`take_embed_reveal`).
    embed_reveal: std::cell::Cell<Option<(Pixels, Pixels)>>,
    /// M10: git's marker blocks of an unmerged file, per buffer version
    /// (`editor/markers.rs`).
    markers: Option<(u64, Vec<weep_git::MarkerBlock>)>,
    /// Vim mode's state in this view, while the mode is on (`editor/vim.rs`).
    vim: Option<vim::VimState>,
    /// A Markdown table's handles, toolbar and typing (`editor/md_table.rs`).
    md_table: md_table::TableState,
    /// The toolbar over a Markdown selection (`editor/md_select.rs`).
    md_select: md_select::SelectToolbar,
    /// The folded link addresses' state (`link_fold`).
    link_fold: link_fold::State,
}

impl EventEmitter<EditorEvent> for EditorView {}

impl Focusable for EditorView {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

pub fn bind_keys(cx: &mut App) {
    // Fallbacks for the keys every editor has; the Fleet keymap in
    // `keymap.rs` binds the rest and may override these.
    use gpui::KeyBinding;
    let ctx = Some("Editor || DiffText");
    cx.bind_keys([
        KeyBinding::new("up", MoveUp, ctx),
        KeyBinding::new("down", MoveDown, ctx),
        KeyBinding::new("left", MoveLeft, ctx),
        KeyBinding::new("right", MoveRight, ctx),
        KeyBinding::new("shift-up", SelectUp, ctx),
        KeyBinding::new("shift-down", SelectDown, ctx),
        KeyBinding::new("shift-left", SelectLeft, ctx),
        KeyBinding::new("shift-right", SelectRight, ctx),
        KeyBinding::new("home", Home, ctx),
        KeyBinding::new("end", End, ctx),
        KeyBinding::new("shift-home", SelectHome, ctx),
        KeyBinding::new("shift-end", SelectEnd, ctx),
        KeyBinding::new("pageup", PageUp, ctx),
        KeyBinding::new("pagedown", PageDown, ctx),
        KeyBinding::new("shift-pageup", SelectPageUp, ctx),
        KeyBinding::new("shift-pagedown", SelectPageDown, ctx),
        KeyBinding::new("escape", Cancel, ctx),
    ]);
    let ctx = Some("Editor");
    cx.bind_keys([
        KeyBinding::new("backspace", Backspace, ctx),
        KeyBinding::new("shift-backspace", Backspace, ctx),
        KeyBinding::new("delete", Delete, ctx),
        KeyBinding::new("enter", Newline, ctx),
        KeyBinding::new("tab", Tab, ctx),
        KeyBinding::new("shift-tab", Outdent, ctx),
    ]);
}

impl EditorView {
    pub fn goto_preview(document: Entity<Document>, cx: &mut Context<Self>) -> Self {
        let mut view = Self::new(document, cx);
        view.read_only = true;
        view.bare = true;
        view.goto_preview = true;
        view
    }

    pub fn new(document: Entity<Document>, cx: &mut Context<Self>) -> Self {
        let cursor = Cursor::new(&document.read(cx).buffer);
        // A shown document parses off the main thread from the start, so
        // nothing drawn with the first frame (the crumbs, the folds) parses
        // a long file on it.
        document.update(cx, |doc, cx| doc.schedule_parse(cx));
        // Any view's edit repaints this one, and tells the workspace.
        cx.subscribe(&document, |_, _doc, event: &DocumentEvent, cx| {
            match event {
                DocumentEvent::Changed => cx.emit(EditorEvent::Changed),
                DocumentEvent::Saved => cx.emit(EditorEvent::Saved),
                DocumentEvent::StatusChanged => {}
            }
            cx.notify();
        })
        .detach();
        let language = document.read(cx).language;
        let options = ViewOptions::for_file(&cx.global::<AppSettings>().settings, language);
        // M8: breakpoints and the execution point repaint the gutter.
        if let Some(store) = BreakpointStore::try_global(cx) {
            cx.observe(&store, |_, _, cx| cx.notify()).detach();
        }
        let debugger = Debugger::global(cx);
        cx.observe(&debugger, |this, _, cx| {
            this.watch_debugger(cx);
            cx.notify();
        })
        .detach();
        let mut view = EditorView {
            document,
            cursor,
            scroll_y: px(0.),
            scroll_x: px(0.),
            last_bounds: Bounds::default(),
            page_height: px(0.),
            tm: TextMetrics::current(cx),
            text_zoom: 1.,
            options,
            focus_handle: cx.focus_handle(),
            dragging: false,
            text_drag: None,
            marked: None,
            search: None,
            search_generation: 0,
            search_marks: None,
            occurrences: None,
            selection_matches: None,
            map: DisplayMap::default(),
            interline: None,
            line_wash: None,
            bare: false,
            goto_preview: false,
            soft_wrap_override: None,
            center_pending: false,
            reveal_x: false,
            goals: inlay::Goals::default(),
            expand_history: Vec::new(),
            expand_last: None,
            gutter_hovered: false,
            breakpoint_menu_row: None,
            lens_boxes: Vec::new(),
            hinted_rows: Vec::new(),
            lens_hovered: None,
            hovered_row: None,
            status_hovered: None,
            status_popup: None,
            blame: None,
            caret_visible: true,
            blink_epoch: 0,
            blink_task: None,
            sticky_rows: Vec::new(),
            space_px: px(0.),
            read_only: false,
            read_only_hint: None,
            run_rows: None,
            sql_driver: None,
            problems_open: false,
            corner_hover: (false, false),
            corner_menu: None,
            corner_open: false,
            problem_expanded: None,
            problem_hovered: None,
            typo_hovered: None,
            hover_position: Point::default(),
            problem_tooltip_shown: false,
            hover_epoch: 0,
            hover_task: None,
            smart: smart::SmartState::default(),
            scroll_rest: Point::default(),
            wheel: None,
            tui_bar: TuiBar::default(),
            tui_bar_drag: false,
            bar: crate::scrollbar::BarState::default(),
            bar_hovered: false,
            pointer_over: false,
            chevron_hovered: false,
            bar_top: px(0.),
            hbar: crate::scrollbar::BarState::default(),
            hbar_hovered: false,
            longest: None,
            badge: (0, 0, 0),
            status_top: px(0.),
            status_beside: std::cell::Cell::new(None),
            top_inset: px(0.),
            caret_glide: None,
            blame_hovered: false,
            debug_watch: None,
            rename: None,
            macro_expansion: None,
            gutter_marks: Vec::new(),
            snippet: None,
            snippet_defs: None,
            embed: None,
            embed_reveal: std::cell::Cell::new(None),
            markers: None,
            vim: None,
            md_table: Default::default(),
            md_select: Default::default(),
            link_fold: Default::default(),
        };
        view.watch_debugger(cx);
        view.watch_coverage(cx);
        view.watch_bookmarks(cx);
        view
    }

    // ---- M6: run icons and problems ---------------------------------------------

    /// A SQL file's connection driver (the databases pack): with one, the
    /// gutter has a run icon per statement; `None` takes them away.
    pub fn set_sql_driver(&mut self, driver: Option<weep_db::Driver>, cx: &mut Context<Self>) {
        if self.sql_driver != driver {
            self.sql_driver = driver;
            self.run_rows = None;
            cx.notify();
        }
    }

    /// The rows of the gutter's run icons with their index: those of
    /// run.json's configurations, or of a source file's runnables
    /// (M7; none in a bare view, a preview).
    fn run_rows(&mut self, cx: &App) -> Vec<(usize, usize)> {
        let doc = self.document.read(cx);
        // `.weep/run.json`, or Fleet's `.fleet/run.json`.
        let is_run_file = doc
            .path
            .as_deref()
            .is_some_and(|p| weep_folder::is_file(p, weep_folder::RUN));
        if let (Some(driver), false, false) = (&self.sql_driver, is_run_file, self.bare) {
            let version = doc.buffer.version();
            if let Some((v, rows)) = &self.run_rows {
                if *v == version {
                    return rows.clone();
                }
            }
            let rows = statement_rows(&doc.buffer.text(), driver);
            self.run_rows = Some((version, rows.clone()));
            return rows;
        }
        if !is_run_file {
            return if self.bare {
                Vec::new()
            } else {
                doc.run_icon_rows()
            };
        }
        let version = doc.buffer.version();
        if let Some((v, rows)) = &self.run_rows {
            if *v == version {
                return rows.clone();
            }
        }
        let rows: Vec<(usize, usize)> = weep_run::config::config_lines(&doc.buffer.text())
            .into_iter()
            .enumerate()
            .filter_map(|(i, l)| l.map(|l| (l, i)))
            .collect();
        self.run_rows = Some((version, rows.clone()));
        rows
    }

    /// The document's syntax errors, while `editor.markupWithoutSmartMode`
    /// shows them.
    pub fn problems(&self, cx: &mut App) -> Vec<Problem> {
        let markup = self.options.markup;
        let level = corner::level(cx, self.document.entity_id());
        corner::by_level(
            self.document.update(cx, |d, _| d.problems(markup).to_vec()),
            level,
        )
    }

    /// The spellchecker's typos while the file's level shows them
    /// (`editor/corner.rs`).
    fn shown_typos(&mut self, cx: &mut App) -> Vec<Range<usize>> {
        match corner::level(cx, self.document.entity_id()).typos() {
            true => self
                .document
                .update(cx, |d, cx| d.misspellings(cx).to_vec()),
            false => Vec::new(),
        }
    }

    /// Moves the caret to the problem after (or before) it, wrapping, and
    /// opens the problems widget on it (`editor/go-to-next-problem`,
    /// `editor/go-to-previous-problem`; Fleet's tooltip calls the first
    /// "Open Problems").
    fn go_to_problem(&mut self, forward: bool, cx: &mut Context<Self>) {
        let problems = self.problems(cx);
        // The "ide" corner's previous and next go through the problems and
        // the typos together and only move the caret: its counters stay, as
        // the IDEs' do (`editor/corner.rs`).
        if corner::is_ide(cx) {
            let typos = self.shown_typos(cx);
            let mut starts: Vec<usize> = problems
                .iter()
                .map(|p| p.range.start)
                .chain(typos.iter().map(|t| t.start))
                .collect();
            starts.sort_unstable();
            starts.dedup();
            let head = self.with_buffer(cx, |c, _| c.selection.head);
            if let Some(to) = corner::step(&starts, head, forward) {
                let at = self.document.read(cx).buffer.offset_to_point(to);
                self.goto(at.row, at.column, cx);
            }
            return;
        }
        if problems.is_empty() {
            return;
        }
        let head = self.with_buffer(cx, |c, _| c.selection.head);
        let ix = if forward {
            problems
                .iter()
                .position(|p| p.range.start > head)
                .unwrap_or(0)
        } else {
            problems
                .iter()
                .rposition(|p| p.range.start < head)
                .unwrap_or(problems.len() - 1)
        };
        self.show_problem(ix, &problems, cx);
    }

    fn show_problem(&mut self, ix: usize, problems: &[Problem], cx: &mut Context<Self>) {
        let Some(problem) = problems.get(ix) else {
            return;
        };
        let point = self
            .document
            .read(cx)
            .buffer
            .offset_to_point(problem.range.start);
        self.goto(point.row, point.column, cx);
        self.problems_open = true;
        self.problem_expanded = Some(ix);
        cx.notify();
    }

    fn go_to_next_problem(&mut self, _: &GoToNextProblem, _: &mut Window, cx: &mut Context<Self>) {
        self.go_to_problem(true, cx);
    }

    fn go_to_previous_problem(
        &mut self,
        _: &GoToPreviousProblem,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.go_to_problem(false, cx);
    }

    /// The status badge's click: the widget opens on the problem at the
    /// caret (the first otherwise), or closes.
    pub fn toggle_problems(&mut self, cx: &mut Context<Self>) {
        if self.problems_open {
            self.problems_open = false;
        } else {
            let problems = self.problems(cx);
            if problems.is_empty() {
                return;
            }
            let head = self.with_buffer(cx, |c, _| c.selection.head);
            self.problem_expanded = problems
                .iter()
                .position(|p| p.range.start <= head && head <= p.range.end.max(p.range.start + 1));
            self.problems_open = true;
        }
        cx.notify();
    }

    /// Closes the widget; whether it was open (Escape's first job).
    pub fn close_problems(&mut self, cx: &mut Context<Self>) -> bool {
        if !self.problems_open {
            return false;
        }
        self.problems_open = false;
        cx.notify();
        true
    }

    /// The problem under the pointer, from the row and a monospace column
    /// (an estimate on a wrapped row).
    fn problem_at(&self, position: Point<Pixels>, cx: &App) -> Option<usize> {
        let offset = self.char_under_pointer(position, cx)?;
        self.document
            .read(cx)
            .cached_problems()
            .iter()
            .position(|p| p.range.start <= offset && offset < p.range.end.max(p.range.start + 1))
    }

    /// The char under the pointer, as `problem_at` finds it.
    fn char_under_pointer(&self, position: Point<Pixels>, cx: &App) -> Option<usize> {
        let bounds = self.last_bounds;
        if !bounds.contains(&position) {
            return None;
        }
        let y = position.y - bounds.origin.y + self.scroll_y;
        let d = self.map.row_at(y);
        if self.map.is_gap(d) {
            return None;
        }
        let (row, seg) = self.map.at(d);
        if seg > 0 {
            return None;
        }
        let x = position.x - bounds.origin.x - self.text_offset() - px(self.tm.gutter_width)
            + self.scroll_x;
        if x < px(0.) {
            return None;
        }
        let col = self.column_under(row, x)?;
        let doc = self.document.read(cx);
        if row >= doc.buffer.line_count() {
            return None;
        }
        let line_start = doc.buffer.line_to_char(row);
        let line_len = doc.buffer.line(row).chars().count();
        Some(line_start + col.min(line_len))
    }

    /// Tracks the problem under the pointer; its tooltip shows after
    /// `editor.hoverTooltipDelayMs`.
    fn hover_problem(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) {
        // The "ide" corner's counters and popup lie over the text: the
        // pointer on them is not on a problem.
        let over_corner = self.corner_hover.0 || self.corner_hover.1;
        let hovered = if self.options.problem_tooltip && self.options.markup && !over_corner {
            self.problem_at(position, cx)
        } else {
            None
        };
        let typo = match (hovered, self.options.problem_tooltip && !over_corner) {
            (None, true) => self.char_under_pointer(position, cx).and_then(|offset| {
                self.document
                    .update(cx, |d, cx| d.misspelling_at(offset, cx))
                    .map(|(r, _)| r)
                    .filter(|r| offset < r.end)
            }),
            _ => None,
        };
        if hovered == self.problem_hovered && typo == self.typo_hovered {
            return;
        }
        self.problem_hovered = hovered;
        self.typo_hovered = typo.clone();
        self.hover_position = position;
        self.problem_tooltip_shown = false;
        self.hover_epoch += 1;
        self.hover_task = None;
        if hovered.is_none() && typo.is_none() {
            cx.notify();
            return;
        }
        let epoch = self.hover_epoch;
        let delay = cx
            .global::<AppSettings>()
            .settings
            .editor_hover_tooltip_delay_ms();
        self.hover_task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(delay))
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.hover_epoch == epoch
                    && (this.problem_hovered.is_some() || this.typo_hovered.is_some())
                {
                    this.problem_tooltip_shown = true;
                    cx.notify();
                }
            });
        }));
    }

    /// The file status badge, the problems widget over the editor's top
    /// right, and the hovered problem's tooltip (batch 11, twelfth pass).
    fn render_problems(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<gpui::AnyElement> {
        let mut out = Vec::new();
        // The bar's track starts under the "ide" corner's row, set below
        // while that row shows.
        self.bar_top = px(0.);
        if !self.options.file_status {
            return out;
        }
        let theme = cx.global::<Theme>().clone();
        let m = *cx.global::<Metrics>();
        let problems = self.problems(cx);
        let count = problems.len();
        let next_chord = crate::keymap::hint_for(cx, "editor/go-to-next-problem");
        let prev_chord = crate::keymap::hint_for(cx, "editor/go-to-previous-problem");
        let ui = |d: gpui::Div| theme.ui_text(d).text_color(theme.popup_text);
        // The badge or the widget's header sits on an island-coloured margin
        // that cuts the current line's wash around it (batch 11).
        // M8 (agent E): under the floating debug panel when it covers this editor.
        // Over a Markdown preview to the right the find bar is not above it.
        let status_top = match self.status_beside.get() {
            Some(_) => px(0.),
            None => self.status_top,
        }
        .max(crate::debug_panel::status_top_under_panel(cx.entity_id(), cx).unwrap_or(px(0.)));
        let shift = self
            .status_beside
            .get()
            .map_or(px(0.), |gap| self.last_bounds.size.width + gap);
        // The box in the middle of the first line (`file_status_top`).
        let box_top = file_status_top(m.file_status_size, self.tm.line_height);
        // On a tall line (zoomed text) the margin stops its own width above
        // the box, with round corners there too, the wash showing over it.
        let (margin_top, margin_pad) = file_status_margin(box_top, m.file_status_margin);
        let cutout = |d: gpui::Div| {
            d.absolute()
                .top(status_top + px(margin_top))
                .right(px(m.file_status_right - m.file_status_margin) - shift)
                .pt(px(margin_pad))
                .when(margin_top > 0., |d| d.rounded_t(px(m.file_status_radius)))
                .px(px(m.file_status_margin))
                .pb(px(m.file_status_margin))
                .bg(theme.island_background)
                .flex()
                .items_center()
        };
        let box_20 = |d: gpui::Stateful<gpui::Div>| {
            d.h(px(m.file_status_size))
                .min_w(px(m.file_status_size))
                .rounded(px(m.file_status_radius))
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
        };
        // The tag's colours follow the worst problem: errors red, warnings
        // yellow, weak warnings and infos grey (M7; the warning and weak
        // states are estimates, batch 12 has not caught them).
        let errors = problems
            .iter()
            .filter(|p| p.severity == Severity::Error)
            .count();
        let warnings = problems
            .iter()
            .filter(|p| p.severity == Severity::Warning)
            .count();
        let (tag_bg, tag_bg_hovered, tag_text) = if errors > 0 {
            (
                theme.problems_error_tag_bg,
                theme.problems_error_tag_bg_hovered,
                theme.problems_error_tag_text,
            )
        } else if warnings > 0 {
            (
                theme.problems_warning_tag_bg,
                theme.problems_warning_tag_bg_hovered,
                theme.problems_warning_tag_text,
            )
        } else {
            (
                theme.problems_weak_tag_bg,
                theme.problems_weak_tag_bg,
                theme.problems_weak_tag_text,
            )
        };
        let badge_count = if errors > 0 {
            errors
        } else if warnings > 0 {
            warnings
        } else {
            count
        };
        // `weep.editor.corner` "ide": a counter per kind present, then the
        // previous and next buttons (`editor/corner.rs`).
        if corner::is_ide(cx) && !self.problems_open {
            let typos = self.shown_typos(cx);
            let counters = corner::counters(&problems, &typos);
            let summary = corner::summary(&counters);
            let compact = corner::is_compact(cx);
            let popup = (self.corner_open || self.corner_menu.is_some()) && !counters.is_empty();
            let glyph = |kind: corner::Kind| corner::kind_icon(kind, &theme, &m);
            let hover = theme.problems_weak_tag_bg;
            // The row runs to the view's edge, its last button over the
            // scroll bar's column (RustRover's form); the bar's track starts
            // under it.
            let row_right = corner::row_right(
                crate::scrollbar::zone(self.tm.scrollbar_thumb, &m),
                m.file_status_size,
            );
            let row_bottom = status_top
                + px(margin_top + margin_pad + m.file_status_size + m.file_status_margin);
            if self.status_beside.get().is_none() {
                self.bar_top = px(corner::track_top(
                    Some(f32::from(row_bottom)),
                    f32::from(self.last_bounds.size.height),
                ));
            }
            // A press on the row is the row's: it neither sets the caret in
            // the text under it (Next went from line 1 again, no further than
            // the first problem) nor reaches the bar.
            let row = cutout(ui(div()))
                .right(px(row_right) - shift)
                .pr(px(0.))
                .occlude()
                .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .rounded_b(px(m.file_status_radius))
                .gap(px(m.corner_gap))
                .map(|d| {
                    if counters.is_empty() {
                        return d.child(
                            box_20(div().id("file-status"))
                                .bg(theme.problems_success_bg)
                                .tooltip(Tooltip::text(summary.clone()))
                                .child(crate::assets::icon(
                                    "weep/check",
                                    m.icon_size,
                                    theme.problems_success_fg,
                                )),
                        );
                    }
                    // Compact View: the worst kind's icon alone.
                    let shown: Vec<(corner::Kind, Option<usize>)> = if compact {
                        vec![(counters[0].0, None)]
                    } else {
                        counters.iter().map(|(k, n)| (*k, Some(*n))).collect()
                    };
                    let counts = shown.into_iter().map(|(kind, n)| {
                        div()
                            .flex()
                            .items_center()
                            .gap(px(m.corner_count_gap))
                            .child(glyph(kind))
                            .children(n.map(|n| n.to_string()))
                    });
                    let arrow = |id: &'static str, icon: &'static str, forward: bool, chord| {
                        let title = if forward {
                            "Next Problem"
                        } else {
                            "Previous Problem"
                        };
                        box_20(div().id(id))
                            .hover(move |s| s.bg(hover))
                            .map(|d| match chord {
                                Some(chord) => d.tooltip(Tooltip::with_shortcut(title, chord)),
                                None => d.tooltip(Tooltip::text(title)),
                            })
                            .on_click(
                                cx.listener(move |this, _, _, cx| this.go_to_problem(forward, cx)),
                            )
                            .child(crate::assets::icon(icon, m.icon_size, theme.text_secondary))
                    };
                    d.child(
                        box_20(div().id("file-status"))
                            .px(px(m.file_status_tag_pad_x))
                            .gap(px(m.corner_gap))
                            .text_color(theme.text_secondary)
                            .hover(move |s| s.bg(hover))
                            .when(popup, |d| d.bg(hover))
                            .on_hover(cx.listener(|this, over: &bool, _, cx| {
                                this.corner_hover.0 = *over;
                                if *over {
                                    this.corner_open = true;
                                    this.problem_hovered = None;
                                    this.typo_hovered = None;
                                    this.problem_tooltip_shown = false;
                                }
                                this.corner_close_later(cx);
                                cx.notify();
                            }))
                            .on_click(|_, window, cx| {
                                window.dispatch_action(
                                    Box::new(crate::actions::ProblemsJumpToTool),
                                    cx,
                                )
                            })
                            .children(counts),
                    )
                    .when(!compact, |d| {
                        d.child(arrow(
                            "corner-previous",
                            "expui/general/chevronUp",
                            false,
                            prev_chord.clone(),
                        ))
                        .child(arrow(
                            "corner-next",
                            "expui/general/chevronDown",
                            true,
                            next_chord.clone(),
                        ))
                    })
                })
                .into_any_element();
            out.push(row);
            let top = row_bottom;
            let right = px(corner::under_right(
                row_right,
                !compact && !counters.is_empty(),
                m.file_status_size,
                m.corner_gap,
            )) - shift;
            // Under the counters, the popup over it when both show.
            out.extend(self.render_reload_projects(
                top + px(m.file_status_margin),
                right,
                &theme,
                &m,
                cx,
            ));
            if popup {
                out.push(self.render_corner_popup(&summary, compact, top, right, &theme, &m, cx));
            }
        } else if !self.problems_open || count == 0 {
            let title = if count == 0 {
                "No problems found"
            } else {
                "Open Problems"
            };
            // Its margin's lower corners are rounded as the badge's (M10 pass, `wrap`:
            // the wash of a wrapped line shows round them).
            let badge = cutout(ui(div()))
                .rounded_b(px(m.file_status_radius))
                .child(
                    box_20(div().id("file-status"))
                        .on_click(cx.listener(|this, _, _, cx| this.toggle_problems(cx)))
                        .map(|d| {
                            if count == 0 {
                                d.bg(theme.problems_success_bg)
                                    .tooltip(Tooltip::text(title))
                                    .child(crate::assets::icon(
                                        "weep/check",
                                        m.icon_size,
                                        theme.problems_success_fg,
                                    ))
                            } else {
                                d.bg(tag_bg)
                                    .hover(move |s| s.bg(tag_bg_hovered))
                                    .px(px(m.file_status_tag_pad_x))
                                    .text_color(tag_text)
                                    .map(|d| match next_chord.clone() {
                                        Some(chord) => {
                                            d.tooltip(Tooltip::with_shortcut(title, chord))
                                        }
                                        None => d.tooltip(Tooltip::text(title)),
                                    })
                                    .child(badge_count.to_string())
                            }
                        }),
                )
                .into_any_element();
            out.push(badge);
            out.extend(self.render_reload_projects(
                status_top
                    + px(margin_top + margin_pad + m.file_status_size + 2. * m.file_status_margin),
                px(m.file_status_right) - shift,
                &theme,
                &m,
                cx,
            ));
        } else {
            let head = self.with_buffer(cx, |c, _| c.selection.head);
            let at_caret = problems
                .iter()
                .position(|p| p.range.start <= head && head <= p.range.end.max(p.range.start + 1));
            let expanded = at_caret.or(self.problem_expanded.filter(|ix| *ix < count));
            // "2 errors", "1 warning"; infos and weak warnings count as
            // problems. M10: errors and warnings together are two tags, each
            // in its colours, 4 apart (`f-widget.png`: 1079.5-1133.5 and
            // 1137.5-1201).
            let plural = |n: usize, word: &str| {
                if n == 1 {
                    format!("1 {word}")
                } else {
                    format!("{n} {word}s")
                }
            };
            let others = count - errors - warnings;
            let mut parts: Vec<(String, (Hsla, Hsla, Hsla))> = Vec::new();
            if errors > 0 {
                parts.push((
                    plural(errors, "error"),
                    (
                        theme.problems_error_tag_bg,
                        theme.problems_error_tag_bg_hovered,
                        theme.problems_error_tag_text,
                    ),
                ));
            }
            if warnings > 0 {
                parts.push((
                    plural(warnings, "warning"),
                    (
                        theme.problems_warning_tag_bg,
                        theme.problems_warning_tag_bg_hovered,
                        theme.problems_warning_tag_text,
                    ),
                ));
            }
            if others > 0 && parts.is_empty() {
                parts.push((
                    plural(others, "problem"),
                    (tag_bg, tag_bg_hovered, tag_text),
                ));
            }
            let tags = parts.len();
            let header =
                cutout(ui(div()))
                    .children(parts.into_iter().enumerate().map(
                        |(i, (label, (bg, hovered, text)))| {
                            box_20(
                                div().id(ElementId::NamedInteger("problems-tag".into(), i as u64)),
                            )
                            .mr(px(if i + 1 == tags {
                                m.problems_header_gap
                            } else {
                                m.problems_tag_gap
                            }))
                            .px(px(m.file_status_tag_pad_x))
                            .bg(bg)
                            .hover(move |s| s.bg(hovered))
                            .text_color(text)
                            .on_click(cx.listener(|this, _, _, cx| this.toggle_problems(cx)))
                            .child(SharedString::from(label))
                        },
                    ))
                    .child(
                        box_20(div().id("problems-filter"))
                            .mr(px(m.problems_button_gap))
                            .hover(|s| s.bg(theme.ghost_hovered))
                            // M10: Fleet's sliders open "Sort by" (no tooltip
                            // in 1.2 s on Linux).
                            .on_click(cx.listener(move |this, _, _, cx| {
                                // The menu's right edge 4 inside the island's,
                                // 3.5 under the button (`problems-sliders-menu.png`:
                                // 1128.5-1268 x 105 under a button ending 101.5).
                                let b = this.last_bounds;
                                let top = b.origin.y
                                    + status_top
                                    + px(box_top + m.file_status_size + 3.5);
                                let right = b.origin.x + b.size.width + shift - px(4.);
                                let left = right - px(m.menu_min_width);
                                cx.emit(EditorEvent::ProblemsSortMenu {
                                    at: point(left, top),
                                });
                            }))
                            .child(crate::assets::icon(
                                "weep/sliders",
                                m.icon_size,
                                theme.icon_secondary,
                            )),
                    )
                    .child(
                        box_20(div().id("problems-close"))
                            .hover(|s| s.bg(theme.ghost_hovered))
                            .tooltip(Tooltip::with_shortcut("Close Problems", "Escape"))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.close_problems(cx);
                            }))
                            .child(crate::assets::icon(
                                "expui/general/close",
                                m.icon_size,
                                theme.icon_secondary,
                            )),
                    )
                    .into_any_element();
            out.push(header);
            let card_top = box_top + m.file_status_size + m.problems_card_gap;
            // M10: the sliders menu's order ("Sort by"), the problems keep
            // their indices.
            let order = problems::sorted_order(
                &problems
                    .iter()
                    .map(|p| (p.severity, p.range.start))
                    .collect::<Vec<_>>(),
                problems::problem_sort(cx),
            );
            let lines: Vec<SharedString> = {
                let doc = self.document.read(cx);
                problems
                    .iter()
                    .map(|p| {
                        format!(":{}", doc.buffer.offset_to_point(p.range.start).row + 1).into()
                    })
                    .collect()
            };
            let mut rows: Vec<gpui::AnyElement> = Vec::with_capacity(count);
            let n = order.len();
            for (at, ix) in order.into_iter().enumerate() {
                let p = &problems[ix];
                let line = lines[ix].clone();
                if expanded == Some(ix) {
                    let place = (line, at == 0, at + 1 == n);
                    rows.push(self.render_expanded_problem(ix, p, place, &theme, &m, cx));
                    continue;
                }
                let message: SharedString = problems::one_line(&p.message).into();
                rows.push(
                    div()
                        .h(px(m.problems_row_height))
                        .flex()
                        .items_center()
                        .pl(px(m.problems_row_pad_left))
                        .pr(px(m.problems_row_pad_right))
                        .child(
                            div()
                                .flex_shrink_0()
                                .mr(px(m.problems_row_text_x
                                    - m.problems_row_pad_left
                                    - m.icon_size))
                                // M10: the other rows' icons are outlines
                                // on Linux (`f-widget.png`).
                                .child(problems::severity_icon(p.severity, false, &theme, &m)),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_color(theme.problems_card_text)
                                .child(message),
                        )
                        .child(
                            div()
                                .flex_shrink_0()
                                .ml(px(m.problems_row_line_gap))
                                .text_color(theme.problems_card_text_secondary)
                                .child(line),
                        )
                        .id(ElementId::NamedInteger("problem-row".into(), ix as u64))
                        .rounded(px(m.popup_row_radius))
                        .cursor_pointer()
                        .hover(|s| s.bg(theme.list_bg_hovered))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            let problems = this.problems(cx);
                            this.show_problem(ix, &problems, cx);
                        }))
                        .into_any_element(),
                );
            }
            let card = div()
                .id("problems-card")
                .w(px(m.problems_card_width))
                .occlude()
                .child(
                    div()
                        .w_full()
                        .p(px(m.problems_card_pad))
                        .rounded(px(m.popup_radius))
                        .border_1()
                        .border_color(theme.popup_border)
                        .bg(theme.popup_bg)
                        .shadow(vec![BoxShadow {
                            color: theme.shadow_medium,
                            offset: point(px(0.), px(m.popup_shadow_offset_y)),
                            blur_radius: px(m.popup_shadow_blur),
                            spread_radius: px(0.),
                            inset: false,
                        }])
                        .flex()
                        .flex_col()
                        .children(rows),
                );
            let hint = |label: &'static str, chord: Option<String>| {
                div()
                    .flex()
                    .items_center()
                    .gap(px(m.problems_hint_chord_gap))
                    .child(div().text_color(theme.text_secondary).child(label))
                    .children(chord.map(|c| div().text_color(theme.text_primary).child(c)))
            };
            let hints = div()
                .mt(px(m.problems_hint_top))
                .mr(px(m.problems_hint_right))
                .flex()
                .items_center()
                .gap(px(m.problems_hint_gap))
                .text_size(px(m.problems_hint_font))
                .whitespace_nowrap()
                .child(hint("Next Problem", next_chord))
                .child(hint("Previous Problem", prev_chord));
            // M10: the card and the hints under it in one column (the
            // expanded card's height follows its wrapped message).
            out.push(
                div()
                    .absolute()
                    .top(px(card_top))
                    .right(px(m.problems_card_right) - shift)
                    .flex()
                    .flex_col()
                    .items_end()
                    .map(|d| theme.ui_text(d))
                    .text_color(theme.popup_text)
                    .child(card)
                    .child(hints)
                    .into_any_element(),
            );
        }
        if self.problem_tooltip_shown {
            if let Some(ix) = self.problem_hovered.filter(|ix| *ix < problems.len()) {
                // M10: Fleet's card, not a tooltip.
                let p = problems[ix].clone();
                out.push(self.render_problem_hover(Some(ix), &p, &theme, &m, window, cx));
            } else if let Some(p) = self.typo_problem(cx) {
                out.push(self.render_problem_hover(None, &p, &theme, &m, window, cx));
            }
        }
        out
    }

    /// The whole-word occurrences of the identifier under the caret (its own
    /// included), cached per buffer version and word. Fleet boxes them for a
    /// caret only; VS Code (`weep.editor.highlightStyle`) also for a
    /// selection inside one word, under its selection highlight's boxes
    /// (`analysis::occurrence_word`).
    fn occurrences(&mut self, cx: &App) -> Vec<Range<usize>> {
        let vscode = self.options.vscode_highlight;
        let doc = self.document.read(cx);
        self.cursor.sync(&doc.buffer);
        let selection = self.cursor.selection.range();
        if (!vscode && !selection.is_empty()) || self.cursor.has_multiple() {
            return Vec::new();
        }
        let Some(range) = analysis::occurrence_word(&doc.buffer, selection) else {
            return Vec::new();
        };
        // Fleet boxes identifiers in code only: none in a plain-text file, none
        // on a keyword (M10 editor forms: `col015` in `wide.txt`, `use` in `main.rs`).
        // VS Code boxes any word, in any file (`weep.editor.highlightStyle`).
        if !vscode
            && (doc.language.is_none() || {
                let byte = doc.buffer.char_to_byte(range.start);
                doc.attribute_at(byte)
                    .is_some_and(|a| a.starts_with("keyword"))
            })
        {
            return Vec::new();
        }
        let word = doc.buffer.slice(range);
        let version = doc.buffer.version();
        match &self.occurrences {
            Some((v, w, found)) if *v == version && *w == word => found.clone(),
            _ => {
                let found = analysis::whole_word_occurrences(&doc.buffer, &word);
                self.occurrences = Some((version, word, found.clone()));
                found
            }
        }
    }

    /// VS Code's selection highlight (`weep.editor.highlightStyle` is
    /// `vscode`): the other case-insensitive matches of the selected text
    /// anywhere in the file, when every selection holds the same text on one
    /// line (`analysis::selection_match_text`). Vim's visual selections are
    /// the cursor's too. Cached per buffer version and selections.
    fn selection_matches(&mut self, cx: &App) -> Vec<Range<usize>> {
        if !self.options.vscode_highlight {
            return Vec::new();
        }
        let doc = self.document.read(cx);
        self.cursor.sync(&doc.buffer);
        let ranges: Vec<Range<usize>> =
            self.cursor.selections().iter().map(|s| s.range()).collect();
        let version = doc.buffer.version();
        if let Some((v, r, found)) = &self.selection_matches {
            if *v == version && *r == ranges {
                return found.clone();
            }
        }
        let found = match ranges
            .first()
            .and_then(|r| analysis::selection_match_text(&doc.buffer, r.clone()))
        {
            Some(text)
                if ranges[1..].iter().all(|r| {
                    analysis::selection_match_text(&doc.buffer, r.clone()).as_deref()
                        == Some(text.as_str())
                }) =>
            {
                analysis::selection_matches(&doc.buffer, &text, &ranges)
            }
            _ => Vec::new(),
        };
        self.selection_matches = Some((version, ranges, found.clone()));
        found
    }

    pub fn path(&self, cx: &App) -> Option<PathBuf> {
        self.document.read(cx).path.clone()
    }

    pub fn title(&self, cx: &App) -> String {
        self.document.read(cx).title()
    }

    pub fn text_zoom(&self) -> f32 {
        self.text_zoom
    }

    /// The split's zoom of the text (`zoom.rs`), drawn from the next frame.
    pub fn set_text_zoom(&mut self, zoom: f32, cx: &mut Context<Self>) {
        if self.text_zoom != zoom {
            self.text_zoom = zoom;
            cx.notify();
        }
    }

    pub fn is_dirty(&self, cx: &App) -> bool {
        self.document.read(cx).is_dirty()
    }

    pub fn language(&self, cx: &App) -> Option<Language> {
        self.document.read(cx).language
    }

    pub fn uses_crlf(&self, cx: &App) -> bool {
        self.document.read(cx).buffer.uses_crlf()
    }

    /// The caret's row and column, after catching up with other views' edits.
    pub fn cursor_position(&mut self, cx: &App) -> TextPoint {
        let doc = self.document.read(cx);
        self.cursor.sync(&doc.buffer);
        // Helix mode: the char its block cursor stands on (`editor/vim.rs`).
        if let Some(at) = self.helix_cursor(cx) {
            return doc.buffer.offset_to_point(at.min(doc.buffer.len_chars()));
        }
        self.cursor.cursor_point(&doc.buffer)
    }

    pub fn caret(&mut self, cx: &App) -> usize {
        self.with_buffer(cx, |c, _| c.selection.head)
    }

    pub fn selection_range(&mut self, cx: &App) -> Range<usize> {
        self.with_buffer(cx, |c, _| c.selection.range())
    }

    pub fn selected_text(&mut self, cx: &App) -> String {
        self.with_buffer(cx, |c, b| c.selected_text(b))
    }

    pub fn version(&self, cx: &App) -> u64 {
        self.document.read(cx).buffer.version()
    }

    /// The buffer row at the top of the view, as the last frame laid it out
    /// (the Markdown preview follows it).
    pub fn top_row(&self) -> usize {
        self.map.at(self.map.row_at(self.scroll_y)).0
    }

    /// Every selection's range, in text order (the `markdown/*` edits run
    /// on each).
    pub fn selection_ranges(&mut self, cx: &App) -> Vec<Range<usize>> {
        self.with_buffer(cx, |c, _| {
            c.selections().iter().map(|s| s.range()).collect()
        })
    }

    /// Replacements made together (one undo step), then `selections` in
    /// their place, the last the primary.
    pub fn replace_and_select(
        &mut self,
        edits: Vec<(Range<usize>, String)>,
        selections: Vec<Range<usize>>,
        cx: &mut Context<Self>,
    ) {
        self.edit(cx, |c, b| {
            c.replace_ranges(b, edits);
            let last = selections.len().saturating_sub(1);
            let selections = selections
                .into_iter()
                .map(|r| weep_text::Selection {
                    anchor: r.start,
                    head: r.end,
                })
                .collect();
            c.set_selections(b, selections, last);
        });
        self.after_edit(cx);
    }

    /// `range`, taken at buffer `version`, moved past the edits since.
    pub fn adjust_range(&self, range: Range<usize>, version: u64, cx: &App) -> Range<usize> {
        let buffer = &self.document.read(cx).buffer;
        let mut range = range;
        if let Some(edits) = buffer.edits_since(version) {
            for edit in edits {
                range = edit.adjust(range.start)..edit.adjust(range.end);
            }
        }
        let len = buffer.len_chars();
        range.start.min(len)..range.end.min(len)
    }

    /// `save-file`: through the document, which trims and writes.
    pub fn save(&mut self, cx: &mut Context<Self>) -> anyhow::Result<()> {
        let caret_rows: Vec<usize> = self.with_buffer(cx, |c, b| {
            c.selections()
                .iter()
                .map(|s| b.offset_to_point(s.head).row)
                .collect()
        });
        let settings = cx.global::<AppSettings>().settings.clone();
        self.document
            .update(cx, |doc, cx| doc.save(&caret_rows, &settings, cx))
    }

    pub fn set_crlf(&mut self, crlf: bool, cx: &mut Context<Self>) {
        self.document.update(cx, |doc, cx| doc.set_crlf(crlf, cx));
    }

    /// Runs a command on this view's cursor and the shared buffer; the
    /// document tells every view, this one included, to repaint.
    fn edit(&mut self, cx: &mut Context<Self>, f: impl FnOnce(&mut Cursor, &mut Buffer)) {
        if self.read_only || self.refuse_edit(cx) {
            return;
        }
        let cursor = &mut self.cursor;
        self.document.update(cx, |doc, cx| {
            cursor.sync(&doc.buffer);
            doc.edit(cx, |buffer| f(cursor, buffer));
        });
    }

    /// Moves this view's cursor; nothing in the buffer changes.
    fn go(&mut self, cx: &App, f: impl FnOnce(&mut Cursor, &Buffer)) {
        let doc = self.document.read(cx);
        self.cursor.sync(&doc.buffer);
        f(&mut self.cursor, &doc.buffer);
    }

    fn with_buffer<R>(&mut self, cx: &App, f: impl FnOnce(&Cursor, &Buffer) -> R) -> R {
        let doc = self.document.read(cx);
        self.cursor.sync(&doc.buffer);
        f(&self.cursor, &doc.buffer)
    }

    fn line_height(&self) -> Pixels {
        px(self.tm.line_height)
    }

    fn rows_per_page(&self) -> usize {
        page_rows(self.page_height.into(), self.line_height().into())
    }

    // ---- folds and the map ----------------------------------------------------

    /// Brings the map up to date with the buffer and the wrap width.
    fn sync_map(&mut self, cx: &App) {
        // An interline block takes the whole display rows nearest its height,
        // so a zoom or a skin (the tui grid's rows) resizes it.
        let blocks: Vec<(usize, usize)> = match &self.interline {
            Some((row, height, _)) => {
                let lh = f32::from(self.line_height());
                let want = height(cx.global::<Metrics>());
                let rows = if lh > 0. {
                    (want / lh).round().max(1.) as usize
                } else {
                    1
                };
                vec![(*row, rows)]
            }
            None => Vec::new(),
        };
        let blocks = match &self.embed {
            Some(embed) => embed::with_fillers(blocks, &embed.fillers),
            None => blocks,
        };
        if self.map.blocks != blocks {
            self.map.blocks = blocks;
            self.map.version = None;
        }
        // Code vision rows (`editor.showCodeVision`) above the rows the
        // server's lenses are on; none in a bare view (a preview).
        let lenses: Vec<usize> = if self.options.code_vision && !self.bare {
            self.document
                .read(cx)
                .code_vision()
                .iter()
                .map(|(row, _)| *row)
                .collect()
        } else {
            Vec::new()
        };
        if self.map.lenses != lenses {
            self.map.lenses = lenses;
            self.map.version = None;
        }
        self.map.lh = self.tm.line_height;
        self.map.lens_h = self.tm.code_vision_height;
        let vim_rows = self.vim_hides_last_row(cx);
        if self.map.vim_rows != vim_rows {
            self.map.vim_rows = vim_rows;
            self.map.version = None;
        }
        let doc = self.document.read(cx);
        let buffer = &doc.buffer;
        let version = buffer.version();
        if self.map.version != Some(version) {
            self.map.move_folds(buffer);
        }
        let wrap_cols = self.wrap_columns();
        // The inlay hints (`editor.showInlayHints`); none in a bare view.
        let shown = self.options.inlay_hints && !self.bare;
        let theme = cx.global::<Theme>();
        // Fleet's hints are in `editor.interline.text.default`, as its code
        // vision (M10 pass: `#68696A` on the editor's `#18191B`).
        let color = if Skin::current(cx) == Skin::Tui {
            theme.text_tertiary
        } else {
            theme.interline_text
        };
        // Fleet's pixel gaps beside the hints, counted in the editor's cell;
        // none on the tui grid (`TextMetrics::on_grid`).
        let pads = inlay::Pads {
            before: self.tm.inlay_hint_gap_before,
            after: self.tm.inlay_hint_gap_after,
            parameter: self.tm.inlay_hint_gap_parameter,
            cell: f32::from(self.space_width()),
        };
        // A Markdown table's cells drawn padded (`editor/md_table.rs`).
        let tables = md_table::aligns_visually(self, cx);
        let hints_for = (shown || tables).then(|| {
            let key = [pads.before, pads.after, pads.parameter, pads.cell].map(f32::to_bits);
            let generation = doc.inlay_generation() ^ (u64::from(tables) << 63);
            (generation, version, wrap_cols, key)
        });
        let mut rewrap = false;
        if self.map.hints_for != hints_for {
            let hints = if shown { doc.inlay_hints() } else { &[] };
            let with_tables;
            let (hints, no_wrap) = if tables {
                let (all, rows) = md_table::with_pads(hints, buffer);
                with_tables = all;
                (&with_tables[..], rows)
            } else {
                (hints, Vec::new())
            };
            let hints = inlay::Hints::new(hints, buffer, wrap_cols, pads, color);
            rewrap =
                wrap_cols.is_some() && (self.map.hints != hints || self.map.no_wrap != no_wrap);
            self.map.no_wrap = no_wrap;
            self.map.hints = hints;
            self.map.hints_for = hints_for;
        }
        self.map.hints.set_color(color);
        // A Markdown link's address drawn as a mark (`editor/link_fold.rs`).
        let hidden = self.options.fold_links
            && !self.bare
            && self.embed.is_none()
            && doc.language == Some(Language::Markdown);
        let hidden = if hidden {
            self.settle_link_folds(cx)
        } else {
            Vec::new()
        };
        let doc = self.document.read(cx);
        let buffer = &doc.buffer;
        let hidden = link_fold::Hidden::new(hidden);
        if self.map.hidden != hidden {
            self.map.hidden = hidden;
            rewrap |= wrap_cols.is_some();
        }
        if self.map.version != Some(version) || self.map.wrap_cols != wrap_cols || rewrap {
            // The same text wrapped at another width (the window resized, a
            // panel dragged, soft wrap toggled): the text at the view's top
            // stays there, as the rows above it wrap into more or fewer.
            let anchor = (self.map.version == Some(version)
                && self.map.wrap_cols != wrap_cols
                && self.scroll_y > px(0.))
            .then(|| self.map.top_anchor(self.scroll_y));
            self.map.rebuild(buffer, wrap_cols);
            if let Some(anchor) = anchor {
                self.scroll_y = self.map.scroll_to_anchor(&anchor);
            }
        }
    }

    /// How far right of the text's left the display row holding `at`
    /// starts its text: a continuation row's wrap indent and its line's own.
    pub(super) fn wrap_x_at(&self, at: TextPoint) -> Pixels {
        let d = self.map.display_row(at.row, at.column);
        match self.map.at(d).1 {
            0 => px(0.),
            _ => px(self.tm.wrap_indent) + self.space_width() * self.map.wrap_indent(at.row) as f32,
        }
    }

    /// Whether the view scrolls sideways: without soft wrap, or with it
    /// while a row left whole (a Markdown table's) is wider than the view.
    pub(super) fn scrolls_sideways(&self) -> bool {
        !self.options.soft_wrap || self.map.wide_cols > 0
    }

    /// `editor.softWrapEnabled`: the columns a row wraps at, from the view's
    /// width (or the first `editor.guides` entry with `guideToSoftWrapBy`).
    fn wrap_columns(&self) -> Option<usize> {
        if !self.options.soft_wrap {
            return None;
        }
        if self.options.wrap_by_guide {
            if let Some(g) = self.options.guides.first() {
                return Some(wrap_marks::guide_columns(*g, self.tm.wrap_mark));
            }
        }
        let space = self.space_width();
        if space <= px(0.) {
            return None;
        }
        let width = self.last_bounds.size.width
            - px(self.tm.gutter_width)
            - px(self.tm.wrap_reserve)
            - px(self.tm.wrap_mark)
            - self.text_offset();
        Some(((width / space).floor() as usize).max(8))
    }

    /// One space's advance: measured in prepaint; before the first frame,
    /// JetBrains Mono's 0.6 em.
    fn space_width(&self) -> Pixels {
        if self.space_px > px(0.) {
            self.space_px
        } else {
            px((self.tm.font_size * 0.6).round())
        }
    }

    /// `editor.centerEditorHorizontally` / `distractionFreeMode`: the editor
    /// area (gutter and text) shifts right to sit centred when the view is
    /// wider; the blame column, when shown, pushes it right by its width.
    fn text_offset(&self) -> Pixels {
        let blame = if self.blame.is_some() {
            px(self.tm.blame_width)
        } else {
            px(0.)
        };
        if !(self.options.centered || self.options.distraction_free) {
            return blame;
        }
        let area = px(self.tm.gutter_width) + self.space_width() * self.tm.centered_columns;
        let centered = ((self.last_bounds.size.width - area) / 2.).max(px(0.));
        match self.tm.cell {
            // On the tui grid the shift is whole columns.
            Some(cell) => px((f32::from(centered) / cell.w).floor() * cell.w) + blame,
            None => centered + blame,
        }
    }

    /// The tui skin: the hunk a row's line-status cell shows. A deletion
    /// (no rows, sitting before its row) is marked on the bottom edge of the
    /// row above it, or on the first row's top when nothing is above.
    fn tui_hunk_at(&self, row: usize, cx: &App) -> Option<usize> {
        let hunks = &self.document.read(cx).hunks;
        hunks
            .iter()
            .position(|h| h.rows > 0 && hunk_covers(h, row))
            .or_else(|| hunks.iter().position(|h| tui_deletion_on(h, row)))
    }

    /// The tui skin: whether `x_in` (from the text offset) is in the
    /// line-status cell.
    fn in_status_cell(&self, x_in: Pixels) -> bool {
        self.tm.cell.is_some_and(|cell| {
            x_in >= px(self.tm.line_status_x) && x_in < px(self.tm.line_status_x + cell.w)
        })
    }

    /// `git/toggle-blame`: shows or hides the blame column.
    pub fn set_blame(&mut self, blame: Option<Vec<weep_git::BlameLine>>, cx: &mut Context<Self>) {
        self.blame = blame;
        cx.notify();
    }

    pub fn blame_shown(&self) -> bool {
        self.blame.is_some()
    }

    fn rebuild_map(&mut self, cx: &App) {
        self.map.version = None;
        self.sync_map(cx);
    }

    /// Folds the block whose head is `row`, for a caller that opens a
    /// document with a part of it folded (a response's headers).
    pub fn fold_at_row(&mut self, row: usize, cx: &mut Context<Self>) {
        self.fold_row(row, cx);
    }

    /// Folds the block whose head is `row`.
    fn fold_row(&mut self, row: usize, cx: &mut Context<Self>) {
        if self.embed.is_some() {
            return;
        }
        let fold = self.document.update(cx, |doc, _| {
            doc.exact_folds()
                .iter()
                .filter(|f| f.start_row == row)
                .max_by_key(|f| f.end_row)
                .cloned()
        });
        let Some(fold) = fold else {
            return;
        };
        let folded = Folded::from_fold(&fold, &self.document.read(cx).buffer);
        if self.map.folds.iter().any(|f| f.start_row == row) {
            return;
        }
        self.map.folds.push(folded);
        self.map.folds.sort_by_key(|f| f.start_row);
        self.rebuild_map(cx);
        // A caret inside the block moves to its head.
        let buffer_rows: Vec<usize> = self.with_buffer(cx, |c, b| {
            c.selections()
                .iter()
                .map(|s| b.offset_to_point(s.head).row)
                .collect()
        });
        if buffer_rows
            .iter()
            .any(|r| *r > fold.start_row && *r <= fold.end_row)
        {
            let at = self
                .map
                .folds
                .iter()
                .find(|f| f.start_row == row)
                .map(|f| f.inner.start);
            if let Some(at) = at {
                self.go(cx, |c, b| c.set_cursor(b, at));
            }
        }
        cx.notify();
    }

    fn unfold_row(&mut self, row: usize, cx: &mut Context<Self>) {
        let before = self.map.folds.len();
        self.map.folds.retain(|f| f.start_row != row);
        if self.map.folds.len() != before {
            self.rebuild_map(cx);
            cx.notify();
        }
    }

    /// Unfolds every block hiding `offset` (so a caret put there shows).
    fn reveal(&mut self, offset: usize, cx: &App) {
        let row = self.document.read(cx).buffer.offset_to_point(offset).row;
        let before = self.map.folds.len();
        self.map
            .folds
            .retain(|f| !(row > f.start_row && row <= f.end_row));
        if self.map.folds.len() != before {
            self.rebuild_map(cx);
        }
    }

    fn reveal_carets(&mut self, cx: &App) {
        let heads: Vec<usize> =
            self.with_buffer(cx, |c, _| c.selections().iter().map(|s| s.head).collect());
        for head in heads {
            self.reveal(head, cx);
        }
    }

    // ---- scrolling ------------------------------------------------------------

    /// Scrolls just enough for the caret's display row to be on screen.
    fn scroll_to_cursor(&mut self, cx: &App) {
        self.sync_map(cx);
        self.reveal_x = true;
        let lh = self.line_height();
        let point = self.cursor_position(cx);
        let row = self.map.display_row(point.row, point.column);
        // A row's code vision comes into view with it.
        let top = self.map.top(
            self.map
                .lens_row(point.row)
                .filter(|_| self.map.segment_of(point.row, point.column) == 0)
                .unwrap_or(row),
        );
        let bottom = self.map.top(row) + lh;
        if self.embed.is_some() {
            // A hosted view never scrolls itself: its host follows the caret
            // (the conflict card's result did not, M10 walkthrough).
            let y = self.last_bounds.origin.y;
            self.embed_reveal.set(Some((y + top, y + bottom)));
            return;
        }
        let height = self.last_bounds.size.height;
        if height <= px(0.) {
            return;
        }
        // Sticky lines cover the top rows; keep the caret below them, and Fleet's
        // margins of whole rows above and below it where the view has room for them.
        // Only the sticky headers above the caret's line can stick over it (the
        // last frame's may belong to a scope the caret has left: Page Up from the
        // end of `main.rs` to line 5 keeps Fleet's one row of margin, M10).
        let sticky = lh * self.sticky_rows.iter().filter(|r| **r < point.row).count() as f32;
        let (above, below) = if height
            >= lh * (EDITOR_SCROLL_MARGIN_TOP_LINES + EDITOR_SCROLL_MARGIN_BOTTOM_LINES + 1.)
                + sticky
        {
            (
                lh * EDITOR_SCROLL_MARGIN_TOP_LINES,
                lh * EDITOR_SCROLL_MARGIN_BOTTOM_LINES,
            )
        } else {
            (px(0.), px(0.))
        };
        // The find bar's band covers the view's top as sticky lines do.
        let covered = sticky + self.top_inset;
        if top < self.scroll_y + covered + above {
            self.scroll_y = (top - covered - above).max(self.min_scroll_y());
        } else if bottom + below > self.scroll_y + height {
            let max = self.max_scroll_y(cx);
            self.scroll_y = (bottom + below - height).min(max.max(bottom - height));
        }
    }

    /// Sideways, without soft wrap: scrolls just enough for the caret to be
    /// in the text area with `EDITOR_SCROLL_MARGIN_COLUMNS` beside it, so
    /// what is typed at a long line's end stays in view.
    fn reveal_caret_x(&mut self, window: &mut Window, cx: &App) {
        let at = self.cursor_position(cx);
        let doc = self.document.read(cx);
        let theme = cx.global::<Theme>();
        let (line, column) = self.map.display_line_at(&doc.buffer, at);
        let shaped =
            shape_display_line(&line, &[], theme, self.tm.font_size, &self.options, window);
        let x = shaped.x_for_index(line.display_byte_for_char(column)) + self.wrap_x_at(at);
        let view = self.last_bounds.size.width
            - self.text_offset()
            - px(self.tm.gutter_width)
            - px(self.tm.wrap_reserve);
        let margin = self.space_width() * EDITOR_SCROLL_MARGIN_COLUMNS;
        self.scroll_x = px(scroll_x_to_show(
            f32::from(self.scroll_x),
            f32::from(x),
            f32::from(view),
            f32::from(margin),
        ));
    }

    /// Positions a jump even when its destination is already visible.
    fn center_cursor_always(&mut self, cx: &App) {
        self.sync_map(cx);
        self.reveal_x = true;
        let height = self.last_bounds.size.height;
        if height <= px(0.) {
            self.center_pending = true;
            return;
        }
        let lh = self.line_height();
        let point = self.cursor_position(cx);
        let row = self.map.display_row(point.row, point.column);
        let max = self.max_scroll_y(cx);
        let above = jump_offset(height, lh, self.goto_preview && self.tm.cell.is_none());
        self.scroll_y = (self.map.top(row) - above).clamp(self.min_scroll_y(), max);
    }

    fn center_cursor(&mut self, cx: &App) {
        self.sync_map(cx);
        self.reveal_x = true;
        let lh = self.line_height();
        let point = self.cursor_position(cx);
        let row = self.map.display_row(point.row, point.column);
        let height = self.last_bounds.size.height;
        if height <= px(0.) {
            // A view not laid out yet (a file Goto opened at a line, M10
            // walkthrough): centred at its first frame.
            self.center_pending = true;
            return;
        }
        let top = self.map.top(row);
        // A row under the find bar's band is out of view (Fleet scrolls a
        // match there into the band's room, M10 editor forms).
        if top < self.scroll_y + self.top_inset || top + lh > self.scroll_y + height {
            let max = self.max_scroll_y(cx);
            self.scroll_y = (top - height / 2.).clamp(self.min_scroll_y(), max);
        }
    }

    /// The scrollable extent: the display rows plus the overscroll past the end
    /// (Fleet's, or Vim's with vim mode on: `editor/vim.rs`).
    fn content_height(&self, cx: &App) -> Pixels {
        if self.embed.is_some() {
            // A hosted view is as tall as its rows (`editor/embed.rs`).
            return self.map.top(self.map.total);
        }
        self.map.top(self.map.total) + self.overscroll(cx)
    }

    fn max_scroll_y(&mut self, cx: &App) -> Pixels {
        self.sync_map(cx);
        if self.embed.is_some() {
            return px(0.);
        }
        (self.content_height(cx) - self.last_bounds.size.height).max(px(0.))
    }

    fn after_edit(&mut self, cx: &mut Context<Self>) {
        self.expand_last = None;
        self.reveal_carets(cx);
        self.scroll_to_cursor(cx);
        self.restart_blink(cx);
        self.smart_after_edit(cx);
        cx.notify();
    }

    fn after_move(&mut self, cx: &mut Context<Self>) {
        // Fleet hides the hovered row's breakpoint hint once the caret moves,
        // until the pointer moves again (M10 editor forms, `fold`, `folded-caret`).
        self.hovered_row = None;
        self.confine_rename(cx);
        self.reveal_carets(cx);
        self.scroll_to_cursor(cx);
        self.restart_blink(cx);
        self.smart_after_move(cx);
        cx.notify();
    }

    /// `editor.caretBlinkingEnabled`: the caret shows for `CARET_BLINK_MS`,
    /// hides as long, while the view has the focus; any key or click shows it.
    fn restart_blink(&mut self, cx: &mut Context<Self>) {
        self.caret_visible = true;
        self.blink_epoch += 1;
        if !self.options.caret_blink {
            self.blink_task = None;
            return;
        }
        let epoch = self.blink_epoch;
        self.blink_task = Some(cx.spawn(async move |this, cx| loop {
            cx.background_executor()
                .timer(Duration::from_millis(CARET_BLINK_MS))
                .await;
            let go_on = this.update(cx, |this, cx| {
                if this.blink_epoch != epoch {
                    return false;
                }
                this.caret_visible = !this.caret_visible;
                cx.notify();
                true
            });
            if !matches!(go_on, Ok(true)) {
                break;
            }
        }));
    }

    // ---- vertical movement through the map -------------------------------------

    /// Up or down by display rows (a wrapped line's segments, past folded
    /// blocks), each caret keeping its display column, inlay hints counted.
    fn move_vertical(&mut self, delta: isize, select: bool, cx: &App) {
        self.sync_map(cx);
        let buffer = &self.document.read(cx).buffer;
        self.cursor.sync(buffer);
        self.map
            .move_carets(&mut self.cursor, &mut self.goals, buffer, delta, select);
    }

    /// Home or End (`end`) by the display row, then the line, as Fleet's
    /// go where lines wrap (`DisplayMap::home_end`).
    fn home_end(&mut self, end: bool, select: bool, cx: &App) {
        self.sync_map(cx);
        let buffer = &self.document.read(cx).buffer;
        self.cursor.sync(buffer);
        self.map.home_end(&mut self.cursor, buffer, end, select);
    }

    // ---- actions --------------------------------------------------------

    fn move_up(&mut self, _: &MoveUp, _: &mut Window, cx: &mut Context<Self>) {
        self.move_vertical(-1, false, cx);
        self.after_move(cx);
    }
    fn move_down(&mut self, _: &MoveDown, _: &mut Window, cx: &mut Context<Self>) {
        self.move_vertical(1, false, cx);
        self.after_move(cx);
    }
    fn move_left(&mut self, _: &MoveLeft, _: &mut Window, cx: &mut Context<Self>) {
        self.go(cx, |c, b| c.move_left(b, false));
        self.after_move(cx);
    }
    fn move_right(&mut self, _: &MoveRight, _: &mut Window, cx: &mut Context<Self>) {
        self.go(cx, |c, b| c.move_right(b, false));
        self.after_move(cx);
    }
    fn select_up(&mut self, _: &SelectUp, _: &mut Window, cx: &mut Context<Self>) {
        self.move_vertical(-1, true, cx);
        self.after_move(cx);
    }
    fn select_down(&mut self, _: &SelectDown, _: &mut Window, cx: &mut Context<Self>) {
        self.move_vertical(1, true, cx);
        self.after_move(cx);
    }
    fn select_left(&mut self, _: &SelectLeft, _: &mut Window, cx: &mut Context<Self>) {
        self.go(cx, |c, b| c.move_left(b, true));
        self.after_move(cx);
    }
    fn select_right(&mut self, _: &SelectRight, _: &mut Window, cx: &mut Context<Self>) {
        self.go(cx, |c, b| c.move_right(b, true));
        self.after_move(cx);
    }
    fn home(&mut self, _: &Home, _: &mut Window, cx: &mut Context<Self>) {
        self.home_end(false, false, cx);
        self.after_move(cx);
    }
    fn end(&mut self, _: &End, _: &mut Window, cx: &mut Context<Self>) {
        self.home_end(true, false, cx);
        self.after_move(cx);
    }
    fn select_home(&mut self, _: &SelectHome, _: &mut Window, cx: &mut Context<Self>) {
        self.home_end(false, true, cx);
        self.after_move(cx);
    }
    fn select_end(&mut self, _: &SelectEnd, _: &mut Window, cx: &mut Context<Self>) {
        self.home_end(true, true, cx);
        self.after_move(cx);
    }
    // Fleet's Page Up and Page Down move the caret a page and scroll only as
    // far as the caret's margins need (M10 editor forms, `scroll`: from line 1
    // the caret goes to 33 and the view to lines 4-35).
    fn page_up(&mut self, _: &PageUp, _: &mut Window, cx: &mut Context<Self>) {
        let rows = self.rows_per_page();
        self.move_vertical(-(rows as isize), false, cx);
        self.after_move(cx);
    }
    fn page_down(&mut self, _: &PageDown, _: &mut Window, cx: &mut Context<Self>) {
        let rows = self.rows_per_page();
        self.move_vertical(rows as isize, false, cx);
        self.after_move(cx);
    }
    fn select_page_up(&mut self, _: &SelectPageUp, _: &mut Window, cx: &mut Context<Self>) {
        let rows = self.rows_per_page();
        self.move_vertical(-(rows as isize), true, cx);
        self.after_move(cx);
    }
    fn select_page_down(&mut self, _: &SelectPageDown, _: &mut Window, cx: &mut Context<Self>) {
        let rows = self.rows_per_page();
        self.move_vertical(rows as isize, true, cx);
        self.after_move(cx);
    }
    fn doc_start(&mut self, _: &DocStart, _: &mut Window, cx: &mut Context<Self>) {
        self.go(cx, |c, b| c.move_doc_start(b, false));
        self.after_move(cx);
    }
    fn doc_end(&mut self, _: &DocEnd, _: &mut Window, cx: &mut Context<Self>) {
        self.go(cx, |c, b| c.move_doc_end(b, false));
        self.after_move(cx);
    }
    fn select_doc_start(&mut self, _: &SelectDocStart, _: &mut Window, cx: &mut Context<Self>) {
        self.go(cx, |c, b| c.move_doc_start(b, true));
        self.after_move(cx);
    }
    fn select_doc_end(&mut self, _: &SelectDocEnd, _: &mut Window, cx: &mut Context<Self>) {
        self.go(cx, |c, b| c.move_doc_end(b, true));
        self.after_move(cx);
    }
    fn word_left(&mut self, _: &WordLeft, _: &mut Window, cx: &mut Context<Self>) {
        self.go(cx, |c, b| c.move_word_left(b, false));
        self.after_move(cx);
    }
    fn word_right(&mut self, _: &WordRight, _: &mut Window, cx: &mut Context<Self>) {
        self.go(cx, |c, b| c.move_word_right(b, false));
        self.after_move(cx);
    }
    fn select_word_left(&mut self, _: &SelectWordLeft, _: &mut Window, cx: &mut Context<Self>) {
        self.go(cx, |c, b| c.move_word_left(b, true));
        self.after_move(cx);
    }
    fn select_word_right(&mut self, _: &SelectWordRight, _: &mut Window, cx: &mut Context<Self>) {
        self.go(cx, |c, b| c.move_word_right(b, true));
        self.after_move(cx);
    }
    fn backspace(&mut self, _: &Backspace, _: &mut Window, cx: &mut Context<Self>) {
        let pairs = self.language(cx).is_some_and(Language::auto_pairs);
        self.edit(cx, |c, b| c.backspace_with(b, pairs));
        self.after_edit(cx);
    }
    fn delete(&mut self, _: &Delete, _: &mut Window, cx: &mut Context<Self>) {
        self.edit(cx, |c, b| c.delete(b));
        self.after_edit(cx);
    }
    fn delete_word_backward(
        &mut self,
        _: &DeleteWordBackward,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.edit(cx, |c, b| c.delete_word_backward(b));
        self.after_edit(cx);
    }
    fn delete_word_forward(
        &mut self,
        _: &DeleteWordForward,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.edit(cx, |c, b| c.delete_word_forward(b));
        self.after_edit(cx);
    }
    fn delete_to_line_start(
        &mut self,
        _: &DeleteToLineStart,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.edit(cx, |c, b| c.delete_to_line_start(b));
        self.after_edit(cx);
    }
    fn delete_to_line_end(&mut self, _: &DeleteToLineEnd, _: &mut Window, cx: &mut Context<Self>) {
        self.edit(cx, |c, b| c.delete_to_line_end(b));
        self.after_edit(cx);
    }
    fn next_symbol(&mut self, _: &NextSymbol, _: &mut Window, cx: &mut Context<Self>) {
        self.step_symbol(true, cx);
    }
    fn previous_symbol(&mut self, _: &PreviousSymbol, _: &mut Window, cx: &mut Context<Self>) {
        self.step_symbol(false, cx);
    }

    /// `editor/move-caret-to-next-symbol` and its previous: the caret to
    /// the next item of the file's structure (`weep_syntax::symbols::
    /// caret_stops`), a single caret with no selection; past the last or
    /// the first, and in a file with no structure, it stays.
    fn step_symbol(&mut self, forward: bool, cx: &mut Context<Self>) {
        let head = self.caret(cx);
        let to = self.document.update(cx, |doc, _| {
            let stops = {
                let outline = doc.outline_symbols().to_vec();
                let rope = doc.buffer.rope();
                weep_syntax::symbols::caret_stops(&outline, |b| {
                    (b < rope.len_bytes()).then(|| rope.byte(b))
                })
            };
            let byte = doc.buffer.char_to_byte(head.min(doc.buffer.len_chars()));
            let end = doc.buffer.rope().len_bytes();
            weep_syntax::symbols::step_stop(&stops, byte, forward)
                .map(|b| doc.buffer.byte_to_char(b.min(end)))
        });
        let Some(to) = to else {
            return;
        };
        self.go(cx, |c, b| c.set_cursor(b, to));
        self.after_move(cx);
    }
    fn delete_line(&mut self, _: &DeleteLine, _: &mut Window, cx: &mut Context<Self>) {
        self.edit(cx, |c, b| c.delete_line(b));
        self.after_edit(cx);
    }
    fn duplicate_line(&mut self, _: &DuplicateLine, _: &mut Window, cx: &mut Context<Self>) {
        self.edit(cx, |c, b| c.duplicate_line(b));
        self.after_edit(cx);
    }
    fn move_line_up(&mut self, _: &MoveLineUp, _: &mut Window, cx: &mut Context<Self>) {
        self.edit(cx, |c, b| c.move_line(b, true));
        self.after_edit(cx);
    }
    fn move_line_down(&mut self, _: &MoveLineDown, _: &mut Window, cx: &mut Context<Self>) {
        self.edit(cx, |c, b| c.move_line(b, false));
        self.after_edit(cx);
    }
    fn newline(&mut self, _: &Newline, _: &mut Window, cx: &mut Context<Self>) {
        let indenter = self.options.indenter;
        let step = line_step(self.language(cx));
        self.edit(cx, |c, b| c.newline_stepped(b, indenter, &step));
        self.after_edit(cx);
    }
    fn newline_below(&mut self, _: &NewlineBelow, _: &mut Window, cx: &mut Context<Self>) {
        let indenter = self.options.indenter;
        let step = line_step(self.language(cx));
        self.edit(cx, |c, b| {
            c.move_line_end(b, false);
            c.newline_stepped(b, indenter, &step);
        });
        self.after_edit(cx);
    }
    fn newline_above(&mut self, _: &NewlineAbove, _: &mut Window, cx: &mut Context<Self>) {
        self.edit(cx, |c, b| {
            if c.cursor_point(b).row == 0 {
                c.set_cursor(b, 0);
                c.newline(b);
                c.move_up(b, false);
            } else {
                c.move_up(b, false);
                c.move_line_end(b, false);
                c.newline(b);
            }
        });
        self.after_edit(cx);
    }
    fn tab(&mut self, _: &Tab, _: &mut Window, cx: &mut Context<Self>) {
        self.edit(cx, |c, b| c.tab(b));
        self.after_edit(cx);
    }
    fn outdent(&mut self, _: &Outdent, _: &mut Window, cx: &mut Context<Self>) {
        self.edit(cx, |c, b| c.outdent(b));
        self.after_edit(cx);
    }
    fn undo(&mut self, _: &Undo, _: &mut Window, cx: &mut Context<Self>) {
        self.smart_after_history();
        self.edit(cx, |c, b| c.undo(b));
        self.after_edit(cx);
    }
    fn redo(&mut self, _: &Redo, _: &mut Window, cx: &mut Context<Self>) {
        self.smart_after_history();
        self.edit(cx, |c, b| c.redo(b));
        self.after_edit(cx);
    }
    fn copy(&mut self, _: &Copy, _: &mut Window, cx: &mut Context<Self>) {
        // A selection in the documentation card is what is copied.
        if let Some(text) = self.hover_selected_text() {
            cx.write_to_clipboard(ClipboardItem::new_string(text));
            return;
        }
        let text = self.selected_or_line(cx);
        cx.write_to_clipboard(ClipboardItem::new_string(text.clone()));
        cx.emit(EditorEvent::Copied(text));
    }
    fn cut(&mut self, _: &Cut, _: &mut Window, cx: &mut Context<Self>) {
        let text = self.selected_or_line(cx);
        cx.write_to_clipboard(ClipboardItem::new_string(text.clone()));
        cx.emit(EditorEvent::Copied(text));
        self.edit(cx, |c, b| {
            if c.selection.is_empty() && !c.has_multiple() {
                c.delete_line(b);
            } else {
                c.delete(b);
            }
        });
        self.after_edit(cx);
    }
    fn paste(&mut self, _: &Paste, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
            self.paste_text(&text, cx);
        }
    }
    /// Pastes `text` (`paste`, `editor/paste-from-history`): with as many
    /// carets as lines, one line each.
    pub fn paste_text(&mut self, text: &str, cx: &mut Context<Self>) {
        let text = text.replace("\r\n", "\n");
        self.edit(cx, |c, b| {
            c.commit();
            c.paste(b, &text);
            c.commit();
        });
        self.after_edit(cx);
    }
    fn select_all(&mut self, _: &SelectAll, _: &mut Window, cx: &mut Context<Self>) {
        self.go(cx, |c, b| c.select_all(b));
        cx.notify();
    }
    /// The language a comment toggle takes its marks from (the web pack),
    /// as its row of the language table: the one the first selection's
    /// text starts in, which inside a file with embedded languages is the
    /// embedded range's own (a `<style>`'s CSS, a `<script>`'s JavaScript
    /// inside HTML: `weep_syntax::SyntaxTree::language_at`), else the
    /// file's own row (two languages may share a grammar: JSON, and JSON
    /// with comments). A bare caret goes by its line's first char that is
    /// not white space.
    fn comment_language(&mut self, cx: &mut Context<Self>) -> Option<&'static weep_lang::Language> {
        let document = self.document.clone();
        let cursor = &mut self.cursor;
        document.update(cx, |doc, _| {
            let language = doc.language?;
            cursor.sync(&doc.buffer);
            let first = cursor.selections().into_iter().map(|s| s.range()).next()?;
            let from = if first.is_empty() {
                doc.buffer
                    .line_to_char(doc.buffer.offset_to_point(first.start).row)
            } else {
                first.start
            };
            let blank = doc.buffer.slice(from..doc.buffer.len_chars());
            let blank = blank.chars().take_while(|c| *c == ' ' || *c == '\t');
            let byte = doc.buffer.char_to_byte(from + blank.count());
            let at = doc.syntax().map_or(language, |t| t.language_at(byte));
            if at != language {
                return Some(at.row());
            }
            let own = doc.path.as_deref().and_then(weep_lang::of_path);
            Some(own.unwrap_or(language.row()))
        })
    }
    fn comment_line(&mut self, _: &CommentLine, _: &mut Window, cx: &mut Context<Self>) {
        let language = self.comment_language(cx);
        if let Some(prefix) = language.and_then(|l| l.line_comment) {
            self.edit(cx, |c, b| c.toggle_line_comment(b, prefix));
        } else if let Some((open, close)) = language.and_then(|l| l.block_comment) {
            // A language with block comments alone (CSS, HTML): the line
            // is set between its marks.
            self.edit(cx, |c, b| c.toggle_block_comment(b, open, close));
        } else {
            return;
        }
        self.after_edit(cx);
    }
    fn comment_block(&mut self, _: &CommentBlock, _: &mut Window, cx: &mut Context<Self>) {
        let language = self.comment_language(cx);
        let Some((open, close)) = language.and_then(|l| l.block_comment) else {
            return;
        };
        self.edit(cx, |c, b| c.toggle_block_comment(b, open, close));
        self.after_edit(cx);
    }
    /// Whether the view soft-wraps its lines, as it last painted them.
    pub fn soft_wraps(&self) -> bool {
        self.options.soft_wrap
    }

    /// `toggle-soft-wrap`: this view's lines wrapped or not, whatever the
    /// settings say, until it closes.
    fn toggle_soft_wrap(&mut self, _: &ToggleSoftWrap, _: &mut Window, cx: &mut Context<Self>) {
        self.soft_wrap_override = Some(!self.options.soft_wrap);
        cx.notify();
    }

    /// Whether the document holds an edit to undo, and one to redo.
    pub fn can_undo_redo(&self, cx: &App) -> (bool, bool) {
        let buffer = &self.document.read(cx).buffer;
        (buffer.can_undo(), buffer.can_redo())
    }

    fn join_lines(&mut self, _: &JoinLines, _: &mut Window, cx: &mut Context<Self>) {
        self.edit(cx, |c, b| {
            let row = c.cursor_point(b).row;
            if row + 1 >= b.line_count() {
                return;
            }
            let end = b.line_to_char(row) + b.line_len(row);
            let next = b.line(row + 1);
            let lead = next.chars().take_while(|ch| ch.is_whitespace()).count();
            let glue = if next.trim().is_empty() { "" } else { " " };
            c.replace_range(b, end..end + 1 + lead, glue);
        });
        self.after_edit(cx);
    }
    /// `complete-statement`: the statement at every caret finished
    /// (`weep_syntax::complete_statement`), one undo step.
    fn complete_statement(
        &mut self,
        _: &CompleteStatement,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.read_only {
            return;
        }
        let Some(language) = self.language(cx) else {
            // A file no grammar reads (plain text): the line below, as in
            // Markdown.
            self.newline_below(&NewlineBelow, window, cx);
            return;
        };
        let (heads, primary) = self.with_buffer(cx, |c, _| {
            let heads: Vec<usize> = c.selections().iter().map(|s| s.head).collect();
            let primary = heads.iter().position(|&h| h == c.selection.head);
            (heads, primary.unwrap_or(0))
        });
        let planned = self.document.update(cx, |doc, _| {
            let text = doc.buffer.text();
            let unit = doc.buffer.indent.unit();
            let bytes: Vec<usize> = heads.iter().map(|&h| doc.buffer.char_to_byte(h)).collect();
            let tree = doc.syntax();
            let planned: Vec<Option<weep_syntax::StatementEdit>> = bytes
                .iter()
                .map(|&at| weep_syntax::complete_statement(language, &text, tree, at, &unit))
                .collect();
            if planned.iter().all(Option::is_none) {
                return None;
            }
            // A caret in a string or a comment stays where it is.
            let planned = planned.into_iter().zip(&bytes).map(|(e, &at)| {
                e.unwrap_or(weep_syntax::StatementEdit {
                    range: at..at,
                    text: String::new(),
                    caret: 0,
                })
            });
            // Carets on one line make the same edit: it goes once.
            let mut edits: Vec<(Range<usize>, String, usize)> = Vec::new();
            let mut primary_edit = 0;
            for (i, e) in planned.enumerate() {
                let start = doc.buffer.byte_to_char(e.range.start);
                let end = doc.buffer.byte_to_char(e.range.end);
                let caret = e.text[..e.caret].chars().count();
                let same = edits
                    .iter()
                    .position(|(r, t, _)| *r == (start..end) && *t == e.text);
                let ix = same.unwrap_or_else(|| {
                    edits.push((start..end, e.text, caret));
                    edits.len() - 1
                });
                if i == primary {
                    primary_edit = ix;
                }
            }
            Some((edits, primary_edit))
        });
        // Every caret inside a string or a comment: nothing to finish.
        let Some((edits, primary)) = planned else {
            return;
        };
        self.edit(cx, |c, b| {
            c.commit();
            c.replace_ranges_with_carets(b, edits, primary);
        });
        self.after_edit(cx);
    }
    fn toggle_case(&mut self, _: &ToggleCase, _: &mut Window, cx: &mut Context<Self>) {
        self.edit(cx, |c, b| c.toggle_case(b));
        self.after_edit(cx);
    }
    /// Escape: back to one empty caret.
    fn cancel(&mut self, _: &Cancel, _: &mut Window, cx: &mut Context<Self>) {
        if self.close_problems(cx) {
            return;
        }
        if self.cancel_text_drag() {
            cx.notify();
            return;
        }
        self.go(cx, |c, b| {
            let head = c.selection.head;
            c.clear_extra();
            c.set_cursor(b, head);
        });
        self.expand_last = None;
        cx.notify();
    }

    // ---- multiple carets ------------------------------------------------------

    /// Above (-1) or below (1), under the carets there: the inlay hints of
    /// a row move its columns.
    fn add_caret_row(&mut self, delta: isize, cx: &App) {
        self.sync_map(cx);
        let buffer = &self.document.read(cx).buffer;
        self.cursor.sync(buffer);
        self.map
            .add_caret(&mut self.cursor, &mut self.goals, buffer, delta);
    }

    fn add_caret_above(&mut self, _: &AddCaretAbove, _: &mut Window, cx: &mut Context<Self>) {
        self.add_caret_row(-1, cx);
        self.after_move(cx);
    }
    fn add_caret_below(&mut self, _: &AddCaretBelow, _: &mut Window, cx: &mut Context<Self>) {
        self.add_caret_row(1, cx);
        self.after_move(cx);
    }
    fn add_carets_to_line_ends(
        &mut self,
        _: &AddCaretsToLineEnds,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.go(cx, |c, b| c.add_carets_to_ends_of_selected_lines(b));
        self.after_move(cx);
    }
    fn select_next_occurrence(
        &mut self,
        _: &SelectNextOccurrence,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.go(cx, |c, b| c.select_next_occurrence(b));
        self.after_move(cx);
    }
    fn select_all_occurrences(
        &mut self,
        _: &SelectAllOccurrences,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.go(cx, |c, b| c.select_all_occurrences(b));
        self.after_move(cx);
    }
    fn unselect_occurrence(
        &mut self,
        _: &UnselectOccurrence,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.go(cx, |c, b| c.unselect_occurrence(b));
        self.after_move(cx);
    }

    // ---- structure: expand, shrink, brackets, folds -----------------------------

    /// `expand-selection`: the word (its camel hump first with
    /// `editor.honorCamelHumps`), then the enclosing syntax nodes outwards.
    fn expand_selection(&mut self, _: &ExpandSelection, _: &mut Window, cx: &mut Context<Self>) {
        let before = self.with_buffer(cx, |c, _| c.selection);
        if self.expand_last != Some(before) {
            self.expand_history.clear();
        }
        let camel = self.options.camel_humps;
        let mut changed = false;
        if before.is_empty() {
            changed = self.with_cursor_mut(cx, |c, b| c.expand_to_word(b, camel));
        }
        if !changed {
            let after = self.document.update(cx, |doc, _| {
                let range = before.range();
                let start = doc.buffer.char_to_byte(range.start);
                let end = doc.buffer.char_to_byte(range.end);
                let node = doc.syntax().and_then(|t| t.expand(start..end))?;
                Some(doc.buffer.byte_to_char(node.start)..doc.buffer.byte_to_char(node.end))
            });
            if let Some(range) = after {
                self.go(cx, |c, b| c.select(b, range.start, range.end));
                changed = true;
            } else if !before.is_empty() {
                let len = self.document.read(cx).buffer.len_chars();
                if before.range() != (0..len) {
                    self.go(cx, |c, b| c.select(b, 0, len));
                    changed = true;
                }
            }
        }
        if changed {
            self.expand_history.push(before);
            self.expand_last = Some(self.with_buffer(cx, |c, _| c.selection));
            self.after_move(cx);
        }
    }

    /// `shrink-selection`: back one `expand-selection` step, else into the
    /// largest child node at the caret.
    fn shrink_selection(&mut self, _: &ShrinkSelection, _: &mut Window, cx: &mut Context<Self>) {
        let current = self.with_buffer(cx, |c, _| c.selection);
        if self.expand_last == Some(current) {
            if let Some(previous) = self.expand_history.pop() {
                self.go(cx, |c, b| c.select(b, previous.anchor, previous.head));
                self.expand_last = Some(previous);
                self.after_move(cx);
                return;
            }
        }
        self.expand_history.clear();
        if current.is_empty() {
            return;
        }
        let inner = self.document.update(cx, |doc, _| {
            let range = current.range();
            let start = doc.buffer.char_to_byte(range.start);
            let end = doc.buffer.char_to_byte(range.end);
            let caret = doc.buffer.char_to_byte(current.head);
            let node = doc.syntax().and_then(|t| t.shrink(start..end, caret))?;
            Some(doc.buffer.byte_to_char(node.start)..doc.buffer.byte_to_char(node.end))
        });
        match inner {
            Some(range) => self.go(cx, |c, b| c.select(b, range.start, range.end)),
            None => self.go(cx, |c, b| {
                let head = c.selection.head;
                c.set_cursor(b, head);
            }),
        }
        self.expand_last = Some(self.with_buffer(cx, |c, _| c.selection));
        self.after_move(cx);
    }

    /// The bracket pair at the caret: the grammar's, else the text scan's.
    fn bracket_pair(&mut self, cx: &mut Context<Self>) -> Option<(usize, usize)> {
        let caret = self.caret(cx);
        self.document.update(cx, |doc, _| {
            let byte = doc.buffer.char_to_byte(caret);
            if let Some(tree) = doc.syntax() {
                if let Some((open, close)) = tree.matching_bracket(byte) {
                    return Some((
                        doc.buffer.byte_to_char(open),
                        doc.buffer.byte_to_char(close),
                    ));
                }
                // A plain-text fallback only where the grammar has no answer
                // because the caret is not on a bracket token at all.
            }
            analysis::matching_bracket(&doc.buffer, caret)
        })
    }

    fn move_to_matching_bracket(
        &mut self,
        _: &MoveToMatchingBracket,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let caret = self.caret(cx);
        let Some((open, close)) = self.bracket_pair(cx) else {
            return;
        };
        // From the opener to after the closer, from the closer to the opener.
        let to = if caret == open || caret == open + 1 {
            close + 1
        } else {
            open
        };
        self.go(cx, |c, b| c.set_cursor(b, to));
        self.after_move(cx);
    }

    /// `editor/collapse-folding`: the innermost block around the caret.
    fn collapse_folding(&mut self, _: &CollapseFolding, _: &mut Window, cx: &mut Context<Self>) {
        // An opened link address the caret is in folds first (`link_fold`).
        if self.fold_link_at_caret(cx) {
            cx.notify();
            return;
        }
        let row = self.cursor_position(cx).row;
        let head = self.document.update(cx, |doc, _| {
            doc.exact_folds()
                .iter()
                .filter(|f| f.start_row <= row && row <= f.end_row)
                .max_by_key(|f| f.start_row)
                .map(|f| f.start_row)
        });
        if let Some(head) = head {
            self.fold_row(head, cx);
            self.scroll_to_cursor(cx);
        }
    }

    /// `editor/expand-folding`: the folded block the caret is on or in.
    fn expand_folding(&mut self, _: &ExpandFolding, _: &mut Window, cx: &mut Context<Self>) {
        if self.open_link_at_caret(cx) {
            cx.notify();
            return;
        }
        let row = self.cursor_position(cx).row;
        let head = self
            .map
            .folds
            .iter()
            .filter(|f| f.start_row <= row && row <= f.end_row)
            .max_by_key(|f| f.start_row)
            .map(|f| f.start_row);
        if let Some(head) = head {
            self.unfold_row(head, cx);
        }
    }

    fn with_cursor_mut<R>(&mut self, cx: &App, f: impl FnOnce(&mut Cursor, &Buffer) -> R) -> R {
        let doc = self.document.read(cx);
        self.cursor.sync(&doc.buffer);
        f(&mut self.cursor, &doc.buffer)
    }

    // ---- what the find bar and the workspace drive ------------------------------

    /// A Markdown preview to the right (`Some(gap)`): the status badge moves
    /// to its top right, as Fleet's does.
    /// Set while the workspace lays out the tab, before this view renders.
    pub fn set_status_beside(&self, gap: Option<Pixels>) {
        self.status_beside.set(gap);
    }

    /// How far below the top the status badge sits (the find bar's band).
    pub fn status_top(&self) -> Pixels {
        self.status_top
    }

    /// Fleet keeps the status badge under the find bar (seventeenth pass).
    pub fn set_status_top(&mut self, top: Pixels, cx: &mut Context<Self>) {
        if self.status_top != top {
            self.status_top = top;
            cx.notify();
        }
    }

    /// The find bar's band (`top_inset`): opening it leaves the view where it
    /// was and adds the band to the scroll range above the text, as Fleet's
    /// thumb shows (M10 editor forms, `find`); closing it takes the band away.
    pub fn set_top_inset(&mut self, inset: Pixels, cx: &mut Context<Self>) {
        if self.top_inset != inset {
            self.top_inset = inset;
            self.scroll_y = self.scroll_y.max(-inset);
            cx.notify();
        }
    }

    /// The top of the scroll range: the find bar's band above the first line.
    fn min_scroll_y(&self) -> Pixels {
        -self.top_inset
    }

    pub fn set_search(&mut self, search: Option<SearchMatches>, cx: &mut Context<Self>) {
        if self.search != search {
            self.search = search;
            self.search_generation += 1;
            cx.notify();
        }
    }

    /// The display rows the find matches mark on the scrollbar, sorted.
    fn search_mark_rows(&mut self, cx: &App) -> Rc<Vec<usize>> {
        let Some(search) = &self.search else {
            return Rc::default();
        };
        let key = (self.search_generation, self.map.generation);
        if let Some((kept, rows)) = &self.search_marks {
            if *kept == key {
                return rows.clone();
            }
        }
        let buffer = &self.document.read(cx).buffer;
        let mut rows: Vec<usize> = search
            .iter()
            .map(|m| {
                let p = buffer.offset_to_point(m.start);
                self.map.display_row(p.row, p.column)
            })
            .collect();
        rows.sort_unstable();
        rows.dedup();
        let rows = Rc::new(rows);
        self.search_marks = Some((key, rows.clone()));
        rows
    }

    /// `select_range` for a byte range (a symbol's name from the syntax tree).
    pub fn select_bytes(&mut self, range: Range<usize>, cx: &mut Context<Self>) {
        let (start, end) = {
            let b = &self.document.read(cx).buffer;
            (b.byte_to_char(range.start), b.byte_to_char(range.end))
        };
        self.select_range(start..end, cx);
    }

    /// A right click: the caret moves there unless the click lands in the
    /// selection (estimate: what most editors do), then the menu opens.
    fn right_click(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        self.focus_handle.focus(window, cx);
        let hit = self.hit(event.position, window, cx);
        // M8: on a breakpoint, its own menu (batch 13); the caret stays
        // (estimate: Fleet's caret was on the line already). A right click
        // on the bare hint keeps the editor's menu (estimate).
        if let Hit::Breakpoint(row) = hit {
            let path = self.document.read(cx).path.clone();
            if let Some(path) = path.filter(|_| self.breakpoint_rows(cx).contains(&row)) {
                self.breakpoint_menu_row = Some(row);
                cx.notify();
                cx.emit(EditorEvent::BreakpointMenu {
                    position: event.position,
                    path,
                    line: row,
                });
                return;
            }
        }
        // A right click on a run icon does nothing (twenty-fourth pass:
        // Fleet opens its menu on the left click).
        if let Hit::RunIcon(_) = hit {
            return;
        }
        // M12: elsewhere on a row's gutter, the gutter's menu (both IDEs
        // add a bookmark from it, the live pass).
        if let Hit::Bookmark(row) | Hit::Chevron(row) | Hit::Breakpoint(row) = hit {
            if let Some(path) = self
                .document
                .read(cx)
                .path
                .clone()
                .filter(|_| self.options.bookmarks)
            {
                cx.emit(EditorEvent::GutterMenu {
                    position: event.position,
                    path,
                    line: row,
                });
                return;
            }
        }
        if let Hit::Text(offset) = hit {
            let inside = self.with_buffer(cx, |c, _| {
                c.selections().iter().any(|s| s.range().contains(&offset))
            });
            if !inside {
                self.go(cx, |c, b| c.set_cursor(b, offset));
                cx.notify();
            }
        }
        cx.emit(EditorEvent::ContextMenu(event.position));
    }

    /// Selects `range` (the caret at its end), unfolding and scrolling to it.
    pub fn select_range(&mut self, range: Range<usize>, cx: &mut Context<Self>) {
        self.go(cx, |c, b| c.select(b, range.start, range.end));
        self.reveal_carets(cx);
        if self.embed.is_some() {
            self.scroll_to_cursor(cx);
        } else {
            self.center_cursor(cx);
        }
        self.restart_blink(cx);
        cx.notify();
    }

    pub fn replace_range(&mut self, range: Range<usize>, text: &str, cx: &mut Context<Self>) {
        self.edit(cx, |c, b| c.replace_range(b, range, text));
        self.after_edit(cx);
    }

    /// Several replacements as one undo step (`replace-all`).
    pub fn replace_ranges(&mut self, edits: Vec<(Range<usize>, String)>, cx: &mut Context<Self>) {
        self.edit(cx, |c, b| c.replace_ranges(b, edits));
        self.after_edit(cx);
    }

    /// A server's edit (a rename, a quick fix, a reformat): the carets stay
    /// where they were in the text.
    pub fn replace_ranges_in_place(
        &mut self,
        edits: Vec<(Range<usize>, String)>,
        cx: &mut Context<Self>,
    ) {
        self.edit(cx, |c, b| c.replace_ranges_in_place(b, edits));
        self.after_edit(cx);
    }

    /// Lays `view` between buffer row `row` and the next over `rows` display
    /// rows that show no text, scrolling with the text (Fleet's interline:
    /// the inline usages); `None` removes it.
    pub fn set_interline(
        &mut self,
        at: Option<(usize, InterlineHeight, gpui::AnyView)>,
        cx: &mut Context<Self>,
    ) {
        let row = at.as_ref().map(|(row, _, _)| *row);
        self.interline = at;
        // Fleet scrolls the block into view with two rows of text under it.
        self.sync_map(cx);
        if let Some((row, rows)) =
            row.and_then(|r| self.map.blocks.iter().find(|b| b.0 == r).copied())
        {
            let height = self.last_bounds.size.height;
            if let Some(start) = self.map.block_start(row) {
                let end = self.map.top(start + rows + 2);
                if height > px(0.) && end > self.scroll_y + height {
                    let max = self.max_scroll_y(cx);
                    let line_top = self.map.top(start.saturating_sub(1));
                    self.scroll_y = (end - height).min(line_top).clamp(self.min_scroll_y(), max);
                }
            }
        }
        cx.notify();
    }

    /// The interline view, placed over its block's rows and clipped to the view.
    fn render_interline(&mut self, cx: &App) -> Option<gpui::AnyElement> {
        let (row, _, view) = self.interline.clone()?;
        self.sync_map(cx);
        let start = self.map.block_start(row)?;
        let rows = self.map.rows.get(row).map_or(0, |r| r.block);
        let lh = self.line_height();
        let top = self.map.top(start) - self.scroll_y;
        Some(
            div()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .overflow_hidden()
                .child(
                    div()
                        .absolute()
                        .left_0()
                        .right_0()
                        .top(top)
                        .h(lh * rows as f32)
                        .child(view),
                )
                .into_any_element(),
        )
    }

    /// `goto/line`: one caret at the 0-based row and column, centred.
    pub fn goto(&mut self, row: usize, column: usize, cx: &mut Context<Self>) {
        self.go(cx, |c, b| c.goto(b, row, column));
        self.reveal_carets(cx);
        // Fleet centres the line even when it was already in view (fifteenth
        // pass, the `smart` scene's jump to 29:5).
        self.center_cursor_always(cx);
        self.restart_blink(cx);
        cx.notify();
    }

    /// One caret at the first character of the 0-based row that is not
    /// blank, brought into view without centring: where a console's send
    /// leaves the caret, on the next statement (`workspace/repl.rs`).
    pub fn move_caret_to_line_start(&mut self, row: usize, cx: &mut Context<Self>) {
        self.go(cx, |c, b| {
            let column = b
                .line(row)
                .chars()
                .take_while(|c| *c == ' ' || *c == '\t')
                .count();
            c.goto(b, row, column)
        });
        self.reveal_carets(cx);
        self.restart_blink(cx);
        cx.notify();
    }

    /// The selection, or the whole current line when there is none (what
    /// Fleet copies on a bare Ctrl+C). Several carets copy their selections
    /// joined by newlines.
    pub(crate) fn selected_or_line(&mut self, cx: &App) -> String {
        self.with_buffer(cx, |c, b| c.selected_or_line(b))
    }

    // ---- mouse ----------------------------------------------------------

    /// The run icon's box's left edge, from the gutter's left. The tui
    /// gutter keeps the run icon in its own first cell.
    fn run_icon_left(&self) -> Pixels {
        if self.options.run_after_numbers && self.tm.cell.is_none() {
            px(self.tm.gutter_number_right + 4.)
        } else {
            px(self.tm.run_icon_x)
        }
    }

    /// Where the menu of the run icon clicked at `position` goes, in window
    /// coordinates: its top-left corner `run_icon_menu_dx` left of the
    /// icon's 16 px box and `run_icon_menu_dy` under it (twenty-fourth
    /// pass); in the tui skin the box's frame on the icon's cell column,
    /// on the row under the icon's.
    fn run_icon_menu_anchor(&self, position: Point<Pixels>, cx: &App) -> Point<Pixels> {
        let bounds = self.last_bounds;
        let lh = self.line_height();
        let d = self
            .map
            .row_at(position.y - bounds.origin.y + self.scroll_y);
        let row_top = bounds.origin.y + self.map.top(d) - self.scroll_y;
        let left = bounds.origin.x + self.text_offset() + self.run_icon_left();
        if self.tm.cell.is_some() {
            return point(left, row_top + lh);
        }
        let m = cx.global::<Metrics>();
        let icon = px(self.tm.icon_size);
        point(
            left - px(m.run_icon_menu_dx),
            row_top + (lh + icon) / 2. + px(m.run_icon_menu_dy),
        )
    }

    /// What a window point lands on: a text offset, a fold chevron, a folded
    /// mark, or a sticky line.
    fn hit(&mut self, position: Point<Pixels>, window: &mut Window, cx: &App) -> Hit {
        self.sync_map(cx);
        self.link_fold.on_mark = None;
        let bounds = self.last_bounds;
        let lh = self.line_height();
        let y_in = position.y - bounds.origin.y;
        if y_in >= px(0.) {
            let sticky = (y_in / lh).floor() as usize;
            if sticky < self.sticky_rows.len() {
                return Hit::Sticky(self.sticky_rows[sticky]);
            }
        }
        let y = y_in + self.scroll_y;
        let d = self.map.row_at(y);
        if let Some(row) = self.map.lens_at(d) {
            return match self.lens_hit(row, position) {
                Some(ix) => Hit::CodeVision(row, ix),
                None => Hit::Gap,
            };
        }
        let (row, seg) = self.map.at(d);
        if position.x - bounds.origin.x < px(self.tm.line_status_hit) {
            if let Some(ix) = self.hunk_at(row, cx) {
                return Hit::LineStatus(ix);
            }
        }
        let x_in = position.x - bounds.origin.x - self.text_offset();
        if self.in_status_cell(x_in) && seg == 0 {
            if let Some(ix) = self.tui_hunk_at(row, cx) {
                return Hit::LineStatus(ix);
            }
        }
        // M8: the breakpoint spot, where the hint shows. A row with a
        // breakpoint gives it the click; elsewhere a run icon keeps its own.
        let on_spot = seg == 0 && self.on_breakpoint_spot(x_in, cx);
        if on_spot && self.breakpoint_rows(cx).contains(&row) {
            return Hit::Breakpoint(row);
        }
        let run_left = self.run_icon_left();
        if self.options.run_in_gutter
            && seg == 0
            && x_in >= run_left
            && x_in < run_left + px(self.tm.icon_size)
        {
            if let Some((_, ix)) = self.run_rows(cx).iter().find(|(r, _)| *r == row) {
                return Hit::RunIcon(*ix);
            }
        }
        // M9: a gutter mark, in the run icon's place.
        if self.options.gutter_marks
            && seg == 0
            && x_in >= run_left
            && x_in < run_left + px(self.tm.icon_size)
        {
            if let Some(ix) = self.gutter_marks.iter().position(|(r, _)| *r == row) {
                return Hit::GutterMark(ix);
            }
        }
        if on_spot {
            return Hit::Breakpoint(row);
        }
        let chevron_left = px(self.tm.fold_chevron_x);
        if x_in >= chevron_left && x_in < chevron_left + px(self.tm.icon_size) && seg == 0 {
            if self.map.fold_at_head(row).is_some() {
                return Hit::Chevron(row);
            }
            let foldable = self.document.update_folds(cx, row);
            if foldable {
                return Hit::Chevron(row);
            }
            // M12: a bookmark where no chevron is.
            if self.bookmark_in_fold_column(row, cx) {
                return Hit::Bookmark(row);
            }
        }
        let buffer = &self.document.read(cx).buffer;
        let range = self.map.segment_range(buffer, row, seg);
        let mut x = x_in - px(self.tm.gutter_width) + self.scroll_x;
        if seg > 0 {
            x -= px(self.tm.wrap_indent) + self.space_width() * self.map.wrap_indent(row) as f32;
        }
        let theme = cx.global::<Theme>();
        let fold = self.map.fold_at_head(row).cloned();
        let line_text = buffer.line(row);
        if let Some(fold) = fold {
            let head = self.map.shown_cols(buffer, row, seg);
            let line = self.map.display_line(buffer, row, &line_text, &head);
            let shaped =
                shape_display_line(&line, &[], theme, self.tm.font_size, &self.options, window);
            let mark_left = shaped.width;
            let mark_right = mark_left + self.space_width() * self.tm.folded_mark_cells;
            if x >= mark_left && x < mark_right {
                return Hit::FoldedMark(row);
            }
            if x >= mark_right {
                let tail_col = fold.inner.end - buffer.line_to_char(fold.end_row);
                let end_text = buffer.line(fold.end_row);
                let tail_line = self
                    .map
                    .display_tail(buffer, fold.end_row, &end_text, tail_col);
                let tail = shape_display_line(
                    &tail_line,
                    &[],
                    theme,
                    self.tm.font_size,
                    &self.options,
                    window,
                );
                let disp = tail.closest_index_for_x(x - mark_right);
                let col = tail_col + tail_line.char_for_display_byte(disp);
                return Hit::Text(buffer.point_to_offset(TextPoint::new(fold.end_row, col)));
            }
            let disp_byte = shaped.closest_index_for_x(x.max(px(0.)));
            let column = line.char_for_display_byte(disp_byte);
            return Hit::Text(buffer.point_to_offset(TextPoint::new(row, column)));
        }
        let line = self.map.display_line(buffer, row, &line_text, &range);
        let shaped =
            shape_display_line(&line, &[], theme, self.tm.font_size, &self.options, window);
        // On a folded link address's mark (`link_fold`): a click opens it.
        let on_mark = line
            .marks
            .iter()
            .find(|m| x >= shaped.x_for_index(m.start) && x < shaped.x_for_index(m.end))
            .map(|m| range.start + line.char_for_display_byte(m.start));
        let disp_byte = shaped.closest_index_for_x(x.max(px(0.)));
        let continues = self.map.continues(row, seg);
        let column = line.clicked_column(disp_byte, &range, continues);
        let on_mark = on_mark.map(|c| buffer.point_to_offset(TextPoint::new(row, c)));
        let hit = Hit::Text(buffer.point_to_offset(TextPoint::new(row, column)));
        self.link_fold.on_mark = on_mark;
        hit
    }

    /// The Fleet skin's scroll bar: its thumb along the view's height, None
    /// when everything shows or the view has no bar (the tui skin's is the
    /// frame's edge, a hosted view's is its host's).
    fn bar_thumb(&mut self, cx: &App) -> Option<crate::scrollbar::Thumb> {
        if self.tm.cell.is_some() || self.tm.scrollbar_thumb <= 0. || self.embed.is_some() {
            return None;
        }
        self.sync_map(cx);
        let view = f32::from(self.last_bounds.size.height);
        crate::scrollbar::thumb(
            f32::from(self.scroll_y + self.top_inset),
            f32::from(self.content_height(cx) + self.top_inset),
            view,
            view - f32::from(self.bar_top),
            self.tm.scrollbar_thumb_min,
        )
    }

    /// The text area: from the gutter's end to where a wrapped line would
    /// end. Its left edge from the view's, and its width.
    fn text_area(&self) -> (Pixels, Pixels) {
        let left = self.text_offset() + px(self.tm.gutter_width);
        let width = self.last_bounds.size.width - left - px(self.tm.wrap_reserve);
        (left, width.max(px(0.)))
    }

    /// How wide the text is taken to be: the longest line's chars at one
    /// space each with the caret's margin after them (an estimate: a tab or
    /// a wide char is more than a space), and never less than what the view
    /// is scrolled to, so the bar's thumb always has a place.
    fn content_width(&mut self, cx: &App) -> Pixels {
        let buffer = &self.document.read(cx).buffer;
        let version = buffer.version();
        let chars = match self.longest {
            // Soft-wrapped: only a row left whole is wider than the view.
            _ if self.options.soft_wrap => self.map.wide_cols,
            Some((v, chars)) if v == version => chars,
            _ => {
                let chars = buffer.longest_line();
                self.longest = Some((version, chars));
                chars
            }
        };
        let text = self.space_width() * (chars as f32 + EDITOR_SCROLL_MARGIN_COLUMNS);
        text.max(self.scroll_x + self.text_area().1)
    }

    /// The bar along the bottom: its thumb along the text area's width,
    /// None when every line fits, with soft wrap, or where the view has no
    /// bar (the tui skin, a merge result).
    fn hbar_thumb(&mut self, cx: &App) -> Option<crate::scrollbar::Thumb> {
        if self.tm.cell.is_some() || self.tm.scrollbar_thumb <= 0. || !self.scrolls_sideways() {
            return None;
        }
        let view = f32::from(self.text_area().1);
        crate::scrollbar::thumb(
            f32::from(self.scroll_x),
            f32::from(self.content_width(cx)),
            view,
            view,
            self.tm.scrollbar_thumb_min,
        )
    }

    /// Whether `position` is on the bottom bar: the zone at the view's
    /// bottom edge, along the text area. The corner is the upright bar's.
    fn on_hbar(&mut self, position: Point<Pixels>, cx: &App) -> bool {
        let bounds = self.last_bounds;
        let zone = crate::scrollbar::zone(self.tm.scrollbar_thumb, cx.global::<Metrics>());
        let across = f32::from(bounds.origin.y + bounds.size.height - position.y);
        let (left, width) = self.text_area();
        let along = position.x - bounds.origin.x - left;
        bounds.contains(&position)
            && crate::scrollbar::in_zone(across, zone)
            && along >= px(0.)
            && along < width
            && !self.on_bar(position, cx)
            && self.hbar_thumb(cx).is_some()
    }

    /// A press on the bottom bar holds its thumb, or brings it under the
    /// pointer first; false for a press anywhere else.
    fn press_hbar(&mut self, event: &MouseDownEvent, cx: &mut Context<Self>) -> bool {
        if !self.on_hbar(event.position, cx) {
            return false;
        }
        let Some(thumb) = self.hbar_thumb(cx) else {
            return false;
        };
        let at = f32::from(event.position.x - self.last_bounds.origin.x - self.text_area().0);
        let (grab, jump) = thumb.press(at);
        self.hbar.drag = Some(grab);
        if let Some(scroll) = jump {
            self.scroll_x = px(scroll).max(px(0.));
        }
        cx.notify();
        true
    }

    /// Whether `position` is on the scroll bar: the zone at the view's right edge.
    fn on_bar(&mut self, position: Point<Pixels>, cx: &App) -> bool {
        let bounds = self.last_bounds;
        let zone = crate::scrollbar::zone(self.tm.scrollbar_thumb, cx.global::<Metrics>());
        let across = f32::from(bounds.origin.x + bounds.size.width - position.x);
        bounds.contains(&position)
            && position.y >= bounds.origin.y + self.bar_top
            && crate::scrollbar::in_zone(across, zone)
            && self.bar_thumb(cx).is_some()
    }

    /// The bar's scroll (from the top of the find bar's band) as the view's.
    fn bar_scroll_to(&mut self, scroll: f32, cx: &mut Context<Self>) {
        let max = self.max_scroll_y(cx);
        self.scroll_y = (px(scroll) - self.top_inset).clamp(self.min_scroll_y(), max);
        cx.notify();
    }

    /// A press on the scroll bar holds the thumb, or brings it under the
    /// pointer first; false for a press anywhere else. Apart from the view's
    /// own presses it serves a host that keeps every other press from the
    /// view (Goto's preview), which the drag and the release then reach as
    /// they do here.
    pub(crate) fn press_bar(&mut self, event: &MouseDownEvent, cx: &mut Context<Self>) -> bool {
        if !self.on_bar(event.position, cx) {
            return false;
        }
        let Some(thumb) = self.bar_thumb(cx) else {
            return false;
        };
        let at = f32::from(event.position.y - self.last_bounds.origin.y - self.bar_top);
        let (grab, jump) = thumb.press(at);
        self.bar.drag = Some(grab);
        if let Some(scroll) = jump {
            self.bar_scroll_to(scroll, cx);
        }
        cx.notify();
        true
    }

    fn mouse_down(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        self.helix_flush(cx);
        self.focus_handle.focus(window, cx);
        if self.press_bar(event, cx) || self.press_hbar(event, cx) {
            return;
        }
        // M9: a click in the text closes the macro expansion.
        self.close_macro_expansion(cx);
        let hit = self.hit(event.position, window, cx);
        let shift = event.modifiers.shift;
        let alt = event.modifiers.alt;
        let clicks = event.click_count;
        if !matches!(hit, Hit::LineStatus(_)) && self.status_popup.take().is_some() {
            cx.notify();
        }
        match hit {
            Hit::LineStatus(ix) => {
                self.status_popup = if self.status_popup == Some(ix) {
                    None
                } else {
                    Some(ix)
                };
                cx.notify();
            }
            Hit::Chevron(row) => {
                if self.map.fold_at_head(row).is_some() {
                    self.unfold_row(row, cx);
                } else {
                    self.fold_row(row, cx);
                }
            }
            Hit::FoldedMark(row) => {
                // Fleet unfolds and puts the caret at the start of the block's
                // inside, just after its opening bracket (sixteenth pass: 7:20 on
                // `pub struct Record {`).
                let at = self.map.fold_at_head(row).map(|f| f.inner.start);
                self.unfold_row(row, cx);
                if let Some(at) = at {
                    self.go(cx, |c, b| c.set_cursor(b, at));
                    self.restart_blink(cx);
                }
            }
            Hit::RunIcon(config) => {
                // The caret goes to the icon's line (unless it is on it), so
                // the chords the menu's rows show (`run/run-in-context`,
                // `debug/debug-in-context`) act on the same configuration.
                let row = self
                    .run_rows(cx)
                    .iter()
                    .find(|(_, ix)| *ix == config)
                    .map(|(r, _)| *r);
                if let Some(row) = row {
                    let on_row = self.with_buffer(cx, |c, b| c.cursor_point(b).row == row);
                    if !on_row {
                        self.go(cx, |c, b| {
                            let at = b.line_to_char(row);
                            c.set_cursor(b, at)
                        });
                        cx.notify();
                    }
                }
                let anchor = self.run_icon_menu_anchor(event.position, cx);
                cx.emit(EditorEvent::RunIcon {
                    config,
                    anchor,
                    shift,
                    alt,
                });
            }
            Hit::Breakpoint(row) => self.toggle_breakpoints(&[row], cx),
            Hit::Bookmark(row) => self.toggle_bookmarks(&[row], cx),
            // M9: the workspace asks the server where the mark leads; a
            // list opens where a run icon's menu does.
            Hit::GutterMark(ix) => {
                if let Some((_, mark)) = self.gutter_marks.get(ix).cloned() {
                    let anchor = self.run_icon_menu_anchor(event.position, cx);
                    cx.emit(EditorEvent::GutterMark { mark, anchor });
                }
            }
            Hit::CodeVision(row, ix) => {
                let lens = self
                    .document
                    .read(cx)
                    .code_vision()
                    .iter()
                    .find(|(r, _)| *r == row)
                    .and_then(|(_, lenses)| lenses.get(ix).cloned());
                if let Some(lens) = lens {
                    cx.emit(EditorEvent::CodeVision { row, lens });
                }
            }
            Hit::Gap => {}
            Hit::Sticky(row) => {
                // A sticky line scrolls its block head to the top.
                let d = self.map.display_row(row, 0);
                self.scroll_y = self.map.top(self.map.lens_row(row).unwrap_or(d));
                cx.notify();
            }
            Hit::Text(_)
                if self.link_fold.on_mark.is_some()
                    && clicks < 2
                    && !shift
                    && !alt
                    && !event.modifiers.secondary(cx) =>
            {
                // A folded link address's mark: it opens (`link_fold`).
                if let Some(start) = self.link_fold.on_mark.take() {
                    self.open_link(start, cx);
                    self.restart_blink(cx);
                    cx.notify();
                }
            }
            Hit::Text(offset) => {
                // Ctrl+click (Cmd on macOS) goes to the declaration (M7).
                if event.modifiers.secondary(cx) && clicks < 2 && self.smart.on {
                    self.go(cx, |c, b| c.set_cursor(b, offset));
                    self.restart_blink(cx);
                    cx.emit(EditorEvent::GoToDefinition { offset });
                    cx.notify();
                    return;
                }
                // A plain press on selected text holds it for a drag.
                if clicks < 2 && !shift && !alt && self.press_selection(offset, event.position, cx)
                {
                    cx.notify();
                    return;
                }
                self.go(cx, |c, b| match clicks {
                    2 => {
                        let range = c.word_range_at(b, offset);
                        c.select(b, range.start, range.end);
                    }
                    n if n >= 3 => {
                        let row = b.offset_to_point(offset).row;
                        let range = c.line_range(b, row);
                        c.select(b, range.start, range.end);
                    }
                    _ => {
                        if shift {
                            let anchor = c.selection.anchor;
                            c.select(b, anchor, offset);
                        } else if alt {
                            // Alt+click: another caret (kept as the primary),
                            // also while a debug session is stopped (Fleet
                            // has no quick evaluate on a click; twenty-fourth
                            // pass).
                            c.add_caret_at(b, offset);
                        } else {
                            c.set_cursor(b, offset);
                        }
                    }
                });
                if clicks < 2 {
                    self.dragging = true;
                }
                self.expand_last = None;
                self.restart_blink(cx);
                cx.notify();
            }
        }
    }

    fn mouse_drag(&mut self, event: &MouseMoveEvent, window: &mut Window, cx: &mut Context<Self>) {
        // The documentation card moved or resized (`editor/smart.rs`).
        if self.drag_hover(event.position, cx) {
            return;
        }
        if let Some(grab) = self.bar.drag {
            // Where the release finds the pointer is where the bar's look goes back to.
            self.bar_hovered = self.on_bar(event.position, cx);
            if let Some(thumb) = self.bar_thumb(cx) {
                let at = f32::from(event.position.y - self.last_bounds.origin.y - self.bar_top);
                self.bar_scroll_to(thumb.drag(at, grab), cx);
            }
            return;
        }
        if let Some(grab) = self.hbar.drag {
            self.hbar_hovered = self.on_hbar(event.position, cx);
            if let Some(thumb) = self.hbar_thumb(cx) {
                let at =
                    f32::from(event.position.x - self.last_bounds.origin.x - self.text_area().0);
                self.scroll_x = px(thumb.drag(at, grab)).max(px(0.));
                cx.notify();
            }
            return;
        }
        if self.text_drag.is_some() {
            let over = match self.hit(event.position, window, cx) {
                Hit::Text(offset) => Some(offset),
                _ => None,
            };
            self.drag_selection(event.position, over, cx);
            return;
        }
        if !self.dragging {
            return;
        }
        if let Hit::Text(offset) = self.hit(event.position, window, cx) {
            self.go(cx, |c, b| {
                let anchor = c.selection.anchor;
                c.select(b, anchor, offset);
            });
            cx.notify();
        }
    }

    fn mouse_up(&mut self, event: &MouseUpEvent, cx: &mut Context<Self>) {
        self.smart.hover_drag = None;
        self.smart.hover_selecting = false;
        self.bar.drag = None;
        self.hbar.drag = None;
        self.dragging = false;
        // A Markdown selection's toolbar waits for the button's release.
        self.md_select_mouse_up();
        // Selected text let go: moved, or copied with Ctrl (Option on macOS).
        self.drop_selection(text_drag::copies(&event.modifiers), cx);
        // Vim mode: a drag's selection is visual mode, a click normal mode.
        self.vim_observe(cx);
        cx.notify();
    }

    /// Hovering the gutter shows the fold chevrons (batch 5).
    fn mouse_hover(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) {
        // No button is down: a bar drag whose release was lost is over.
        let on_bar = self.on_bar(position, cx);
        if on_bar != self.bar_hovered || self.bar.drag.is_some() {
            self.bar_hovered = on_bar;
            self.bar.drag = None;
            cx.notify();
        }
        let on_hbar = self.on_hbar(position, cx);
        if on_hbar != self.hbar_hovered || self.hbar.drag.is_some() {
            self.hbar_hovered = on_hbar;
            self.hbar.drag = None;
            cx.notify();
        }
        let bounds = self.last_bounds;
        if bounds.contains(&position) != self.pointer_over {
            self.pointer_over = !self.pointer_over;
            cx.notify();
        }
        let x_in = position.x - bounds.origin.x - self.text_offset();
        let in_gutter = bounds.contains(&position) && x_in < px(self.tm.gutter_width);
        let mut lens = None;
        let menu_row = self.breakpoint_menu_row;
        let row = if bounds.contains(&position) {
            let y = position.y - bounds.origin.y + self.scroll_y;
            let d = self.map.row_at(y);
            match self.map.lens_at(d) {
                // A code vision row is no line's: no breakpoint hint on it.
                Some(row) => {
                    lens = self.lens_hit(row, position).map(|ix| (row, ix));
                    None
                }
                None => Some(self.map.at(d).0),
            }
        } else {
            None
        };
        if lens != self.lens_hovered {
            self.lens_hovered = lens;
            cx.notify();
        }
        // On a fold chevron (the hit test's rule): the pointer is the hand.
        let chevron_left = px(self.tm.fold_chevron_x);
        let on_chevron = in_gutter
            && x_in >= chevron_left
            && x_in < chevron_left + px(self.tm.icon_size)
            && row.is_some_and(|row| {
                let y = position.y - bounds.origin.y + self.scroll_y;
                self.map.at(self.map.row_at(y)).1 == 0
                    && (self.map.fold_at_head(row).is_some() || self.document.update_folds(cx, row))
            });
        if on_chevron != self.chevron_hovered {
            self.chevron_hovered = on_chevron;
            cx.notify();
        }
        let status = match row {
            Some(r) if self.in_status_cell(x_in) => self.tui_hunk_at(r, cx),
            Some(r) if position.x - bounds.origin.x < px(self.tm.line_status_hit) => {
                self.hunk_at(r, cx)
            }
            _ => None,
        };
        let blame_hovered = self.tm.cell.is_some()
            && self.blame.is_some()
            && bounds.contains(&position)
            && x_in < px(0.)
            && x_in >= -px(self.tm.blame_width);
        if in_gutter != self.gutter_hovered
            || row != self.hovered_row
            || status != self.status_hovered
            || blame_hovered != self.blame_hovered
        {
            self.gutter_hovered = in_gutter;
            self.hovered_row = row;
            self.status_hovered = status;
            self.blame_hovered = blame_hovered;
            cx.notify();
        }
        // M8: the right-clicked breakpoint's tooltip comes back once the
        // pointer has left its spot.
        if menu_row.is_some() && (row != menu_row || !self.on_breakpoint_spot(x_in, cx)) {
            self.breakpoint_menu_row = None;
            cx.notify();
        }
        self.hover_problem(position, cx);
        self.smart_track_pointer(position, cx);
    }

    /// The code vision entry above buffer row `row` under a window point,
    /// from the boxes the last frame laid out.
    fn lens_hit(&self, row: usize, position: Point<Pixels>) -> Option<usize> {
        let x =
            position.x - self.last_bounds.origin.x - self.text_offset() - px(self.tm.gutter_width)
                + self.scroll_x;
        self.lens_boxes
            .iter()
            .find(|(r, _, span)| *r == row && span.contains(&x))
            .map(|(_, ix, _)| *ix)
    }

    /// The hunk whose rows hold `row` (a deletion sits on its row).
    fn hunk_at(&self, row: usize, cx: &App) -> Option<usize> {
        self.document
            .read(cx)
            .hunks
            .iter()
            .position(|h| hunk_covers(h, row))
    }

    /// The line-status popup: ↓ and ↑ step through the hunks, Revert puts
    /// HEAD's lines back, Diff opens the Changed Files tab (M4, later), ×
    /// closes (ninth pass: a 198 × 35.33 popup-coloured pill 39.33 above the
    /// hunk, 6 inside the island).
    fn render_status_popup(&mut self, cx: &mut Context<Self>) -> Option<gpui::AnyElement> {
        let ix = self.status_popup?;
        let (row, count) = {
            let doc = self.document.read(cx);
            (doc.hunks.get(ix)?.row, doc.hunks.len())
        };
        let theme = cx.global::<Theme>().clone();
        let tm = self.tm;
        let d = self.map.display_row(row, 0);
        let top = self.map.top(d) - self.scroll_y - px(tm.line_status_popup_above);
        let m = *cx.global::<Metrics>();
        let button = |id: &'static str, label: &'static str, enabled: bool| {
            div()
                .id(id)
                .h_full()
                .px(px(m.popup_row_pad_x))
                .flex()
                .items_center()
                .rounded(px(m.popup_row_radius))
                .text_color(if enabled {
                    theme.popup_text
                } else {
                    theme.text_secondary
                })
                .when(enabled, |d| {
                    d.cursor_pointer().hover(|s| s.bg(theme.list_bg_hovered))
                })
                .child(label)
        };
        let separator = || {
            div()
                .w(px(1.))
                .h(px(m.find_bar_separator_height))
                .mx(px(m.find_bar_separator_gap_left))
                .bg(theme.separator)
        };
        Some(
            deferred(
                div()
                    .id("line-status-popup")
                    .occlude()
                    .absolute()
                    .top(top)
                    .left(px(tm.line_status_popup_left))
                    .w(px(tm.line_status_popup_width))
                    .h(px(tm.line_status_popup_height))
                    .px(px(m.popup_pad))
                    .flex()
                    .items_center()
                    .rounded(px(m.popup_radius))
                    .border_1()
                    .border_color(theme.popup_border)
                    .bg(theme.popup_bg)
                    .map(|d| theme.ui_text(d))
                    .shadow(vec![BoxShadow {
                        color: theme.shadow_medium,
                        offset: point(px(0.), px(m.popup_shadow_offset_y)),
                        blur_radius: px(m.popup_shadow_blur),
                        spread_radius: px(0.),
                        inset: false,
                    }])
                    .child(
                        button("status-next", "↓", ix + 1 < count).on_click(
                            cx.listener(move |this, _, _, cx| this.step_status_popup(1, cx)),
                        ),
                    )
                    .child(button("status-prev", "↑", ix > 0).on_click(
                        cx.listener(move |this, _, _, cx| this.step_status_popup(-1, cx)),
                    ))
                    .child(separator())
                    .child(
                        button("status-revert", "Revert", true).on_click(cx.listener(
                            move |this, _, _, cx| {
                                this.document.update(cx, |d, cx| d.revert_hunk(ix, cx));
                                this.status_popup = None;
                                cx.notify();
                            },
                        )),
                    )
                    .child(
                        button("status-diff", "Diff", true)
                            .tooltip(crate::tooltip::Tooltip::text("Show Diff"))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.status_popup = None;
                                cx.emit(EditorEvent::ShowDiff);
                                cx.notify();
                            })),
                    )
                    .child(separator())
                    .child(button("status-close", "×", true).on_click(cx.listener(
                        |this, _, _, cx| {
                            this.status_popup = None;
                            cx.notify();
                        },
                    ))),
            )
            .into_any_element(),
        )
    }

    fn step_status_popup(&mut self, by: isize, cx: &mut Context<Self>) {
        let Some(ix) = self.status_popup else {
            return;
        };
        let next = ix as isize + by;
        let (row, count) = {
            let doc = self.document.read(cx);
            let Some(h) = doc.hunks.get(next.max(0) as usize) else {
                return;
            };
            (h.row, doc.hunks.len())
        };
        if next < 0 || next as usize >= count {
            return;
        }
        self.status_popup = Some(next as usize);
        let offset = self.document.read(cx).buffer.line_to_char(row);
        self.reveal(offset, cx);
        cx.notify();
    }

    fn scroll(&mut self, event: &ScrollEvent, cx: &mut Context<Self>) {
        if self.embed.is_some() && self.read_only && self.tm.cell.is_none() {
            // The host has already applied wheel sensitivity and smoothing.
            let step = if cfg!(target_os = "windows") {
                px(crate::theme::metrics::GIT_WHEEL_LINE)
            } else {
                self.line_height()
            };
            let dx = event.delta.pixel_delta(step).x;
            if dx != px(0.) {
                let max = self.content_width(cx) - self.text_area().1;
                self.scroll_x = (self.scroll_x - dx).clamp(px(0.), max.max(px(0.)));
                cx.notify();
            }
            return;
        }
        let mut delta = crate::wheel::pixels(event, self.line_height(), cx);
        if self.embed.is_some() {
            delta.y = px(0.);
        }
        if let Some(cell) = self.tm.cell {
            // The tui grid: a trackpad's deltas gather until they make a
            // whole row (or column), and the view moves by those.
            let (rows, rest_y) = whole_steps(self.scroll_rest.y, delta.y, cell.h);
            let (cols, rest_x) = whole_steps(self.scroll_rest.x, delta.x, cell.w);
            self.scroll_rest = Point {
                x: rest_x,
                y: rest_y,
            };
            let max = self.max_scroll_y(cx);
            let max_rows = (max / px(cell.h)).ceil();
            let row = (self.scroll_y / px(cell.h)).round();
            self.scroll_y = px(cell.h) * (row - rows).clamp(0., max_rows.max(0.));
            if !self.scrolls_sideways() {
                self.scroll_x = px(0.);
            } else {
                let col = (self.scroll_x / px(cell.w)).round();
                self.scroll_x = px(cell.w) * (col - cols).max(0.);
            }
            cx.notify();
            return;
        }
        // A notch glides there, a touchpad's delta is there at once.
        let max = self.max_scroll_y(cx);
        self.wheel_scroll(event, delta, max, cx);
        cx.notify();
    }

    // ---- utf16 bridging for the platform's text input --------------------

    fn char_to_utf16(&self, offset: usize, cx: &App) -> usize {
        let rope = self.document.read(cx).buffer.rope();
        rope.char_to_utf16_cu(offset.min(rope.len_chars()))
    }

    fn utf16_to_char(&self, utf16: usize, cx: &App) -> usize {
        let rope = self.document.read(cx).buffer.rope();
        rope.utf16_cu_to_char(utf16.min(rope.len_utf16_cu()))
    }

    fn selection(&mut self, cx: &App) -> Selection {
        self.with_buffer(cx, |c, _| c.selection)
    }
}

// ---- the tui skin: the frame's edges and the editor's boxes -------------------

/// A problem's mark in the tui skin's rows: a glyph and its colour.
fn severity_glyph(severity: Severity, theme: &Theme) -> (&'static str, Hsla) {
    match severity {
        Severity::Error => ("✗", theme.problem_error_underline),
        Severity::Warning => ("▲", theme.problem_warning_underline),
        Severity::Weak => ("△", theme.problem_weak_underline),
        Severity::Info => ("●", theme.problem_info_underline),
    }
}

impl EditorView {
    /// What the tui skin sets into the editor island's frame: the problems
    /// badge at the top edge's right end (` ✓ `, or ` ✗ 3  ▲ 1 `; a click
    /// toggles the problems widget, as Fleet's badge does) and the scroll
    /// bar on the right edge (the frame line is its rail; the marks are
    /// ticks on it; a click or a drag scrolls).
    pub fn tui_edges(editor: &Entity<EditorView>, cell: Cell, cx: &App) -> skin::Edges {
        let this = editor.read(cx);
        let theme = cx.global::<Theme>();
        let mut edges = skin::Edges::default();
        if this.options.file_status {
            let (errors, warnings, count) = this.badge;
            let mut parts: Vec<(String, Hsla)> = Vec::new();
            if count == 0 {
                parts.push(("✓".into(), theme.text_positive));
            } else {
                if errors > 0 {
                    parts.push((format!("✗ {errors}"), theme.problem_error_underline));
                }
                if warnings > 0 {
                    parts.push((format!("▲ {warnings}"), theme.problem_warning_underline));
                }
                if errors + warnings == 0 {
                    parts.push((format!("△ {count}"), theme.problem_weak_underline));
                }
            }
            let mut children: Vec<gpui::AnyElement> = Vec::new();
            let mut cols = 0;
            for (i, (text, color)) in parts.into_iter().enumerate() {
                let gap = if i == 0 { " " } else { "  " };
                cols += Cell::text_cols(gap) + Cell::text_cols(&text);
                children.push(div().child(gap).into_any_element());
                children.push(
                    div()
                        .text_color(color)
                        .child(SharedString::from(text))
                        .into_any_element(),
                );
            }
            children.push(div().child(" ").into_any_element());
            // Before the badge: a click on the badge stays where it was.
            let reload = this.tui_reload_projects(cell, theme, cx);
            edges.top_end_cols = cols + 1;
            if let Some((reload, cols)) = reload {
                edges.top_end.push(reload);
                edges.top_end_cols += cols;
            }
            let open = this.problems_open;
            let e = editor.clone();
            edges.top_end.push(
                div()
                    .id("tui-problems-badge")
                    .flex()
                    .flex_shrink_0()
                    .h(px(cell.h))
                    .whitespace_nowrap()
                    .cursor_pointer()
                    .when(open, |d| d.bg(theme.list_bg_selected))
                    .hover(|s| s.bg(theme.list_bg_hovered))
                    .on_click(move |_, _, cx| e.update(cx, |e, cx| e.toggle_problems(cx)))
                    .children(children)
                    .into_any_element(),
            );
        }
        let e = editor.clone();
        let bar = gpui::canvas(
            |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
            move |bounds, hitbox, window, cx| {
                let m = *cx.global::<Metrics>();
                let theme = cx.global::<Theme>().clone();
                let (bar, dragging) = {
                    let ed = e.read(cx);
                    (ed.tui_bar.clone(), ed.tui_bar_drag)
                };
                let thumb = if dragging {
                    theme.scrollbar_thumb_pressed
                } else if hitbox.is_hovered(window) {
                    theme.scrollbar_thumb_hovered
                } else {
                    theme.scrollbar_thumb
                };
                skin::paint_scrollbar(
                    window,
                    bounds,
                    cell,
                    bar.offset,
                    bar.visible,
                    bar.total,
                    None,
                    thumb,
                    &m,
                );
                // The marks: a tick across the centre of the cell their row
                // scales to.
                let rows = Cell::fit(bounds.size.height, cell.h);
                if rows > 0 && bar.total > 0. {
                    let t = px(skin::stroke(window, &m));
                    for (row, color) in &bar.marks {
                        let r = ((*row as f32 / bar.total) * rows as f32)
                            .floor()
                            .min((rows - 1) as f32);
                        let y = px(skin::snap(
                            window,
                            f32::from(bounds.origin.y) + (r + 0.5) * cell.h,
                        )) - t;
                        fill_cells(
                            window,
                            bounds.origin.x + px(cell.w * 0.2),
                            bounds.origin.x + px(cell.w * 0.8),
                            y,
                            t * 2.,
                            *color,
                        );
                    }
                }
                let _ = bar.rows;
                if bar.total <= bar.visible {
                    return;
                }
                let (down, moved, up) = (e.clone(), e.clone(), e.clone());
                let hb = hitbox.clone();
                window.on_mouse_event(move |ev: &MouseDownEvent, phase, window, cx| {
                    if phase == DispatchPhase::Bubble
                        && ev.button == MouseButton::Left
                        && hb.is_hovered(window)
                    {
                        down.update(cx, |ed, cx| {
                            ed.tui_bar_drag = true;
                            ed.scroll_bar_to(ev.position.y, bounds, cx);
                        });
                    }
                });
                window.on_mouse_event(move |ev: &MouseMoveEvent, phase, _, cx| {
                    if phase == DispatchPhase::Bubble
                        && ev.pressed_button == Some(MouseButton::Left)
                        && moved.read(cx).tui_bar_drag
                    {
                        moved.update(cx, |ed, cx| ed.scroll_bar_to(ev.position.y, bounds, cx));
                    }
                });
                window.on_mouse_event(move |ev: &MouseUpEvent, phase, _, cx| {
                    if phase == DispatchPhase::Bubble
                        && ev.button == MouseButton::Left
                        && up.read(cx).tui_bar_drag
                    {
                        up.update(cx, |ed, cx| {
                            ed.tui_bar_drag = false;
                            cx.notify();
                        });
                    }
                });
            },
        )
        .size_full();
        edges.right = Some(bar.into_any_element());
        edges
    }

    /// A click or drag at window `y` on the tui scroll bar (`bounds`): the
    /// thumb centres there, on a whole row.
    fn scroll_bar_to(&mut self, y: Pixels, bounds: Bounds<Pixels>, cx: &mut Context<Self>) {
        let bar = self.tui_bar.clone();
        if bounds.size.height <= px(0.) {
            return;
        }
        let frac = ((y - bounds.origin.y) / bounds.size.height).clamp(0., 1.);
        let top = frac * bar.total - bar.visible / 2.;
        let lh = self.line_height();
        let max_rows = (self.max_scroll_y(cx) / lh).ceil().max(0.);
        self.scroll_y = lh * top.round().clamp(0., max_rows);
        cx.notify();
    }

    /// The tui skin's problems: the counts for the frame's badge, the
    /// widget as a box under it (one row per problem, `✗ 12:5  message`, the
    /// one at the caret filled with its fixes under it) and the hovered
    /// problem's tooltip as a row of cells (a box when it has several lines).
    fn render_problems_tui(
        &mut self,
        cell: Cell,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<gpui::AnyElement> {
        let mut out = Vec::new();
        let problems = self.problems(cx);
        let count = problems.len();
        let errors = problems
            .iter()
            .filter(|p| p.severity == Severity::Error)
            .count();
        let warnings = problems
            .iter()
            .filter(|p| p.severity == Severity::Warning)
            .count();
        if self.badge != (errors, warnings, count) {
            // The frame drew the old counts this frame.
            self.badge = (errors, warnings, count);
            skin::redraw(window);
        }
        if !self.options.file_status {
            return out;
        }
        let theme = cx.global::<Theme>().clone();
        let m = *cx.global::<Metrics>();
        let w = px(cell.w);
        let body_cols = Cell::fit(self.last_bounds.size.width, cell.w);
        let body_rows = Cell::fit(self.last_bounds.size.height, cell.h);
        if self.problems_open && count > 0 && body_cols >= 16 && body_rows >= 4 {
            let head = self.with_buffer(cx, |c, _| c.selection.head);
            let at_caret = problems
                .iter()
                .position(|p| p.range.start <= head && head <= p.range.end.max(p.range.start + 1));
            let expanded = at_caret.or(self.problem_expanded.filter(|ix| *ix < count));
            let fixes: Vec<String> = expanded
                .and_then(|ix| self.fix_titles(ix).cloned())
                .unwrap_or_default();
            // M10: in the sliders menu's order.
            let order = problems::sorted_order(
                &problems
                    .iter()
                    .map(|p| (p.severity, p.range.start))
                    .collect::<Vec<_>>(),
                problems::problem_sort(cx),
            );
            let doc = self.document.read(cx);
            let mut widest = 0;
            let mut lines: Vec<gpui::AnyElement> = Vec::new();
            for ix in order {
                let p = &problems[ix];
                let at = doc.buffer.offset_to_point(p.range.start);
                let loc = format!("{}:{}", at.row + 1, at.column + 1);
                let message = p.message.lines().next().unwrap_or("").to_string();
                let (glyph, color) = severity_glyph(p.severity, &theme);
                widest = widest.max(2 + loc.chars().count() + 2 + message.chars().count());
                let selected = expanded == Some(ix);
                lines.push(
                    div()
                        .id(ElementId::NamedInteger("problem-row".into(), ix as u64))
                        .flex()
                        .flex_shrink_0()
                        .h(px(cell.h))
                        .px(w)
                        .whitespace_nowrap()
                        .overflow_hidden()
                        .cursor_pointer()
                        .when(selected, |d| d.bg(theme.list_bg_selected))
                        .hover(|s| s.bg(theme.list_bg_hovered))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            let problems = this.problems(cx);
                            this.show_problem(ix, &problems, cx);
                        }))
                        .child(div().w(w).flex_shrink_0().text_color(color).child(glyph))
                        .child(div().w(w).flex_shrink_0())
                        .child(
                            div()
                                .flex_shrink_0()
                                .text_color(theme.text_secondary)
                                .child(SharedString::from(loc)),
                        )
                        .child(div().w(w * 2.).flex_shrink_0())
                        .child(
                            div()
                                .text_color(theme.popup_text)
                                .child(SharedString::from(message)),
                        )
                        .into_any_element(),
                );
                if selected {
                    // The server's quick fixes, one row each under it.
                    let row = |text: String, color: Hsla| {
                        div()
                            .flex_shrink_0()
                            .h(px(cell.h))
                            .pl(w * 3.)
                            .pr(w)
                            .whitespace_nowrap()
                            .overflow_hidden()
                            .text_color(color)
                            .child(SharedString::from(text))
                    };
                    if fixes.is_empty() {
                        lines.push(
                            row("No fixes available".into(), theme.text_tertiary)
                                .into_any_element(),
                        );
                        widest = widest.max(2 + 18);
                    }
                    for (fix, title) in fixes.iter().enumerate() {
                        widest = widest.max(4 + title.chars().count());
                        lines.push(
                            row(format!("↪ {title}"), theme.link)
                                .id(ElementId::NamedInteger(
                                    "problem-fix".into(),
                                    (ix * 1000 + fix) as u64,
                                ))
                                .cursor_pointer()
                                .hover(|s| s.bg(theme.list_bg_hovered))
                                .on_click(cx.listener(move |_, _, _, cx| {
                                    cx.emit(EditorEvent::ApplyProblemFix { problem: ix, fix });
                                }))
                                .into_any_element(),
                        );
                    }
                }
            }
            let rows = (lines.len() + 2).min(body_rows);
            let cols = (widest + 4).clamp(24, body_cols);
            let plural = |n: usize, word: &str| {
                if n == 1 {
                    format!("1 {word}")
                } else {
                    format!("{n} {word}s")
                }
            };
            let mut parts = Vec::new();
            if errors > 0 {
                parts.push(plural(errors, "error"));
            }
            if warnings > 0 {
                parts.push(plural(warnings, "warning"));
            }
            if parts.is_empty() {
                parts.push(plural(count, "problem"));
            }
            let hints: Vec<String> = [
                ("editor/go-to-next-problem", "next"),
                ("editor/go-to-previous-problem", "prev"),
            ]
            .iter()
            .filter_map(|(action, word)| {
                crate::keymap::hint_for(cx, action).map(|c| format!("{c} {word}"))
            })
            .collect();
            let body = div()
                .size_full()
                .flex()
                .flex_col()
                .children(lines)
                .into_any_element();
            // M10: Fleet's sliders as a ` ≡ ` on the frame, its "Sort by"
            // menu under it.
            let sort = div()
                .id("problems-sort")
                .flex_shrink_0()
                .cursor_pointer()
                .text_color(theme.text_secondary)
                .hover(|s| s.bg(theme.list_bg_hovered))
                .child(" ≡ ")
                .on_click(cx.listener(|_, e: &gpui::ClickEvent, _, cx| {
                    let at = e.position();
                    cx.emit(EditorEvent::ProblemsSortMenu {
                        at: point(at.x, at.y + px(Cell::current(cx).h)),
                    });
                }))
                .into_any_element();
            let mut b = skin::boxed(
                cell,
                cols,
                rows,
                vec![skin::title(parts.join(", "), theme.popup_text), sort],
                Vec::new(),
                body,
                theme.popup_bg,
                theme.border,
                &theme,
                m,
            );
            if !hints.is_empty() && rows > 2 && cols > 6 {
                b = b.child(
                    div()
                        .absolute()
                        .top(cell.rows(rows - 1))
                        .left(cell.cols(2))
                        .max_w(cell.cols(cols - 4))
                        .h(px(cell.h))
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .bg(theme.popup_bg)
                        .text_color(theme.text_tertiary)
                        .child(SharedString::from(format!(" {} ", hints.join("  ")))),
                );
            }
            out.push(
                b.id("problems-card")
                    .occlude()
                    .absolute()
                    .top_0()
                    .right_0()
                    .into_any_element(),
            );
        }
        if self.problem_tooltip_shown {
            let typo = self.typo_problem(cx);
            if let Some(p) = self
                .problem_hovered
                .and_then(|ix| problems.get(ix))
                .or(typo.as_ref())
            {
                let at = self.hover_position - self.last_bounds.origin;
                let col = (at.x / w).floor().max(0.) as usize;
                let row = (at.y / px(cell.h)).floor().max(0.) as usize + 1;
                let lines: Vec<&str> = p.message.lines().take(12).collect();
                let longest = lines.iter().map(|l| l.chars().count()).max().unwrap_or(0);
                let tip = if lines.len() <= 1 {
                    // One line: a row of cells, a cell of margin each side.
                    let cols = longest + 2;
                    div()
                        .h(px(cell.h))
                        .w(cell.cols(cols))
                        .bg(theme.tooltip_bg)
                        .text_color(theme.tooltip_text)
                        .font_family(theme.mono_font.clone())
                        .text_size(px(cell.font_size))
                        .line_height(px(cell.h))
                        .whitespace_nowrap()
                        .child(SharedString::from(format!(" {} ", p.message.trim())))
                        .into_any_element()
                } else {
                    let cols = (longest + 4).min(body_cols.max(8));
                    let body = div()
                        .flex()
                        .flex_col()
                        .px(w)
                        .text_color(theme.tooltip_text)
                        .children(lines.iter().map(|l| {
                            div()
                                .h(px(cell.h))
                                .whitespace_nowrap()
                                .child(SharedString::from(l.to_string()))
                        }))
                        .into_any_element();
                    skin::boxed(
                        cell,
                        cols,
                        lines.len() + 2,
                        Vec::new(),
                        Vec::new(),
                        body,
                        theme.tooltip_bg,
                        theme.border,
                        &theme,
                        m,
                    )
                    .into_any_element()
                };
                let cols = if lines.len() <= 1 {
                    longest + 2
                } else {
                    longest + 4
                };
                let col = col.min(body_cols.saturating_sub(cols));
                out.push(
                    div()
                        .absolute()
                        .left(cell.cols(col))
                        .top(cell.rows(row))
                        .child(tip)
                        .into_any_element(),
                );
            }
        }
        out
    }

    /// The tui skin's line-status popup: a one-row box above the hunk (under
    /// it at the top), ` ↓  ↑   Revert  Diff   × `, its buttons filling on
    /// hover.
    fn render_status_popup_tui(
        &mut self,
        cell: Cell,
        cx: &mut Context<Self>,
    ) -> Option<gpui::AnyElement> {
        let ix = self.status_popup?;
        let (row, count) = {
            let doc = self.document.read(cx);
            (doc.hunks.get(ix)?.row, doc.hunks.len())
        };
        let theme = cx.global::<Theme>().clone();
        let m = *cx.global::<Metrics>();
        let d = self.map.display_row(row, 0) as isize;
        let first = (self.scroll_y / px(cell.h)).round() as isize;
        let rel = d - first;
        let top = if rel >= 3 { rel - 3 } else { rel + 1 }.max(0) as usize;
        let button = |id: &'static str, label: &'static str, enabled: bool| {
            div()
                .id(id)
                .flex_shrink_0()
                .h(px(cell.h))
                .w(cell.cols(Cell::text_cols(label)))
                .whitespace_nowrap()
                .text_color(if enabled {
                    theme.popup_text
                } else {
                    theme.text_secondary
                })
                .when(enabled, |d| {
                    d.cursor_pointer().hover(|s| s.bg(theme.list_bg_hovered))
                })
                .child(label)
        };
        let gap = |n: usize| div().flex_shrink_0().w(cell.cols(n));
        let row_el = div()
            .flex()
            .child(
                button("status-next", " ↓ ", ix + 1 < count)
                    .on_click(cx.listener(move |this, _, _, cx| this.step_status_popup(1, cx))),
            )
            .child(
                button("status-prev", " ↑ ", ix > 0)
                    .on_click(cx.listener(move |this, _, _, cx| this.step_status_popup(-1, cx))),
            )
            .child(gap(1))
            .child(
                button("status-revert", " Revert ", true).on_click(cx.listener(
                    move |this, _, _, cx| {
                        this.document.update(cx, |d, cx| d.revert_hunk(ix, cx));
                        this.status_popup = None;
                        cx.notify();
                    },
                )),
            )
            .child(
                button("status-diff", " Diff ", true).on_click(cx.listener(|this, _, _, cx| {
                    this.status_popup = None;
                    cx.emit(EditorEvent::ShowDiff);
                    cx.notify();
                })),
            )
            .child(gap(1))
            .child(
                button("status-close", " × ", true).on_click(cx.listener(|this, _, _, cx| {
                    this.status_popup = None;
                    cx.notify();
                })),
            )
            .into_any_element();
        // ↓ ↑, a gap, Revert Diff, a gap, ×: 3 + 3 + 1 + 8 + 6 + 1 + 3.
        let inner = 25;
        Some(
            deferred(
                skin::boxed(
                    cell,
                    inner + 2,
                    3,
                    Vec::new(),
                    Vec::new(),
                    row_el,
                    theme.popup_bg,
                    theme.border,
                    &theme,
                    m,
                )
                .id("line-status-popup")
                .occlude()
                .absolute()
                .top(cell.rows(top))
                .left(self.text_offset()),
            )
            .into_any_element(),
        )
    }
}

/// What a point in the view lands on.
enum Hit {
    Text(usize),
    Chevron(usize),
    FoldedMark(usize),
    Sticky(usize),
    /// A git line-status bar on the island's edge (the hunk's index).
    LineStatus(usize),
    /// A run icon (its index, as in `EditorEvent::RunIcon`).
    RunIcon(usize),
    /// A code vision entry: the buffer row it is above and its index there.
    CodeVision(usize, usize),
    /// A code vision row away from its entries: nothing to do.
    Gap,
    /// M8: the breakpoint spot of a buffer row's gutter (the hint's place).
    Breakpoint(usize),
    /// M9: a gutter mark (its index in `EditorView::gutter_marks`).
    GutterMark(usize),
    /// M12: a bookmark in the fold column (its buffer row).
    Bookmark(usize),
}

/// Whether a hunk's rows hold `row`; a deletion sits on the row after it.
fn hunk_covers(hunk: &weep_git::Hunk, row: usize) -> bool {
    if hunk.rows == 0 {
        hunk.row == row
    } else {
        row >= hunk.row && row < hunk.row + hunk.rows
    }
}

/// A wheel delta gathered onto `rest`, in whole steps of `pitch`: the steps
/// it makes (signed, as the delta: positive scrolls back) and what is left.
/// A turn the other way drops what was gathered.
fn whole_steps(rest: Pixels, delta: Pixels, pitch: f32) -> (f32, Pixels) {
    let rest = if f32::from(rest) * f32::from(delta) < 0. {
        px(0.)
    } else {
        rest
    };
    let total = f32::from(rest + delta);
    let steps = (total / pitch.max(1.)).trunc();
    (steps, px(total - steps * pitch.max(1.)))
}

/// The tui skin: whether a deletion's mark sits on `row` (on its bottom
/// edge; on row 0's top for a deletion before the first row).
fn tui_deletion_on(hunk: &weep_git::Hunk, row: usize) -> bool {
    hunk.rows == 0 && (hunk.row == row + 1 || (hunk.row == 0 && row == 0))
}

/// Whether `row` heads a foldable block, asked of the document.
trait FoldQuery {
    fn update_folds(&self, cx: &App, row: usize) -> bool;
}

impl FoldQuery for Entity<Document> {
    fn update_folds(&self, cx: &App, row: usize) -> bool {
        // `folds()` needs `&mut Document`; without a mutable context the
        // cached folds are read when fresh, else nothing is foldable here.
        let doc = self.read(cx);
        doc.cached_folds().iter().any(|f| f.start_row == row)
    }
}

/// The byte offset of char column `col` in `line`.
fn byte_of_col(line: &str, col: usize) -> usize {
    line.char_indices()
        .nth(col)
        .map(|(b, _)| b)
        .unwrap_or(line.len())
}

impl EntityInputHandler for EditorView {
    fn text_for_range(
        &mut self,
        range: Range<usize>,
        adjusted_range: &mut Option<Range<usize>>,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<String> {
        let start = self.utf16_to_char(range.start, cx);
        let end = self.utf16_to_char(range.end, cx);
        *adjusted_range = Some(self.char_to_utf16(start, cx)..self.char_to_utf16(end, cx));
        Some(self.document.read(cx).buffer.slice(start..end))
    }

    fn selected_text_range(
        &mut self,
        _ignore_disabled_input: bool,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        let selection = self.selection(cx);
        let range = selection.range();
        Some(UTF16Selection {
            range: self.char_to_utf16(range.start, cx)..self.char_to_utf16(range.end, cx),
            reversed: selection.head < selection.anchor,
        })
    }

    fn marked_text_range(
        &self,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Range<usize>> {
        self.marked
            .clone()
            .map(|r| self.char_to_utf16(r.start, cx)..self.char_to_utf16(r.end, cx))
    }

    fn unmark_text(&mut self, _window: &mut Window, _cx: &mut Context<Self>) {
        self.marked = None;
    }

    /// Typed text. One character goes through `type_char` (auto-pairs and the
    /// indenter); anything longer (a paste through the IME, a dead-key
    /// composition) is inserted as it is.
    fn replace_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(range) = range.or_else(|| {
            self.marked
                .clone()
                .map(|r| self.char_to_utf16(r.start, cx)..self.char_to_utf16(r.end, cx))
        }) {
            let start = self.utf16_to_char(range.start, cx);
            let end = self.utf16_to_char(range.end, cx);
            self.go(cx, |c, b| {
                if (start..end) != c.selection.range() {
                    c.select(b, start, end);
                }
            });
        }
        // Vim mode: typing goes through the engine (`editor/vim.rs`).
        if self.vim_typed(text, cx) {
            return;
        }
        self.marked = None;
        let pairs = self.language(cx).is_some_and(Language::auto_pairs);
        let indenter = self.options.indenter;
        let mut chars = text.chars();
        let md_mark = self.md_table_mark(cx);
        match (chars.next(), chars.next()) {
            (Some(c), None) => {
                self.edit(cx, |cur, b| cur.type_char(b, c, pairs, indenter));
                // WEEP's autocorrect (`editor/spell.rs`).
                self.autocorrect_typed(c, cx);
            }
            _ => self.edit(cx, |c, b| c.insert(b, text)),
        }
        self.after_edit(cx);
        // A Markdown table formatted as one types (`editor/md_table.rs`).
        self.md_table_typed(md_mark, cx);
        self.smart_typed(text, cx);
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        new_text: &str,
        new_selected_range: Option<Range<usize>>,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.helix_flush(cx);
        let start = match range.or_else(|| {
            self.marked
                .clone()
                .map(|r| self.char_to_utf16(r.start, cx)..self.char_to_utf16(r.end, cx))
        }) {
            Some(range) => {
                let start = self.utf16_to_char(range.start, cx);
                let end = self.utf16_to_char(range.end, cx);
                self.go(cx, |c, b| c.select(b, start, end));
                start
            }
            None => self.selection(cx).range().start,
        };
        self.edit(cx, |c, b| c.insert(b, new_text));
        let len = new_text.chars().count();
        self.marked = Some(start..start + len);
        if let Some(sel) = new_selected_range {
            let a = start + new_text[..new_text.len().min(sel.start)].chars().count();
            let e = start + new_text[..new_text.len().min(sel.end)].chars().count();
            self.go(cx, |c, b| c.select(b, a, e));
        }
        self.after_edit(cx);
    }

    fn bounds_for_range(
        &mut self,
        range_utf16: Range<usize>,
        element_bounds: Bounds<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let offset = self.utf16_to_char(range_utf16.start, cx);
        self.sync_map(cx);
        let doc = self.document.read(cx);
        let at = doc.buffer.offset_to_point(offset);
        let theme = cx.global::<Theme>();
        let (line, column) = self.map.display_line_at(&doc.buffer, at);
        let shaped =
            shape_display_line(&line, &[], theme, self.tm.font_size, &self.options, window);
        let x = shaped.x_for_index(line.display_byte_for_char(column)) + self.wrap_x_at(at);
        let lh = self.line_height();
        let d = self.map.display_row(at.row, at.column);
        Some(Bounds::new(
            point(
                element_bounds.origin.x + self.text_offset() + px(self.tm.gutter_width) + x
                    - self.scroll_x,
                element_bounds.origin.y + self.map.top(d) - self.scroll_y,
            ),
            size(px(self.tm.caret_width), lh),
        ))
    }

    fn character_index_for_point(
        &mut self,
        point: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<usize> {
        match self.hit(point, window, cx) {
            Hit::Text(offset) => Some(self.char_to_utf16(offset, cx)),
            _ => None,
        }
    }
}

// ---- M8: breakpoints and the execution point -------------------------------------

/// The breakpoint spot of the gutter, from the island's left: the hint's
/// circle widened to an icon box around its centre (estimate: Fleet's hit
/// area unmeasured; the tui skin's is the first cell). The left edge and
/// the width.
fn breakpoint_spot(tm: &TextMetrics) -> (Pixels, Pixels) {
    let width = tm.icon_size.max(tm.breakpoint_hint_size);
    let centre = tm.breakpoint_hint_x + tm.breakpoint_hint_size / 2.;
    (px(centre - width / 2.), px(width))
}

/// The breakpoints in view (row, form) and the execution point (row, top frame).
type DebugMarks = (Vec<(usize, Look)>, Option<(usize, bool)>);

/// The same file, also when one path came through a symlink (the adapter
/// reports the source paths it was built with); only paths with the same
/// file name reach the disk.
fn same_file(a: &std::path::Path, b: &std::path::Path) -> bool {
    a == b
        || a.file_name() == b.file_name()
            && matches!(
                (std::fs::canonicalize(a), std::fs::canonicalize(b)),
                (Ok(x), Ok(y)) if x == y
            )
}

impl EditorView {
    /// Observes the active debug session, whose execution point the gutter
    /// paints; called again whenever the sessions change.
    fn watch_debugger(&mut self, cx: &mut Context<Self>) {
        let active = Debugger::global(cx).read(cx).active();
        self.debug_watch = active.map(|s| cx.observe(&s, |_, _, cx| cx.notify()));
    }

    /// The rows of the file's breakpoints, in order.
    fn breakpoint_rows(&self, cx: &App) -> Vec<usize> {
        let Some(path) = self.document.read(cx).path.as_deref() else {
            return Vec::new();
        };
        BreakpointStore::global(cx)
            .read(cx)
            .in_file(path)
            .iter()
            .map(|b| b.line)
            .collect()
    }

    /// The gutter's debug marks for a frame: each breakpoint's row and form
    /// (none while `editor.showBreakpoints` is off), and the execution
    /// point's row in this file with whether it is the top frame.
    fn debug_marks(&self, show: bool, cx: &App) -> DebugMarks {
        let Some(path) = self.document.read(cx).path.as_deref() else {
            return (Vec::new(), None);
        };
        let breakpoints = if show {
            BreakpointStore::global(cx)
                .read(cx)
                .in_file(path)
                .iter()
                .map(|b| (b.line, b.look()))
                .collect()
        } else {
            Vec::new()
        };
        let execution = Debugger::global(cx)
            .read(cx)
            .execution_point(cx)
            .filter(|p| same_file(&p.path, path))
            .map(|p| (p.line, p.top));
        (breakpoints, execution)
    }

    /// Whether `x_in` (from the island's left) is on the breakpoint spot
    /// of a view that takes breakpoints: a file's, not a preview's.
    fn on_breakpoint_spot(&self, x_in: Pixels, cx: &App) -> bool {
        let (left, width) = breakpoint_spot(&self.tm);
        self.options.show_breakpoints
            && !self.read_only
            && self.document.read(cx).path.is_some()
            && x_in >= left
            && x_in < left + width
    }

    /// The rows holding a caret, each once.
    fn caret_rows(&mut self, cx: &App) -> Vec<usize> {
        let mut rows: Vec<usize> = self.with_buffer(cx, |c, b| {
            c.selections()
                .iter()
                .map(|s| b.offset_to_point(s.head).row)
                .collect()
        });
        rows.sort_unstable();
        rows.dedup();
        rows
    }

    /// Runs `f` on the store for the file's path and each of `rows`.
    fn on_breakpoints(
        &mut self,
        rows: &[usize],
        cx: &mut Context<Self>,
        f: impl Fn(&mut BreakpointStore, &std::path::Path, usize, &mut Context<BreakpointStore>),
    ) {
        if self.read_only {
            return;
        }
        let Some(path) = self.document.read(cx).path.clone() else {
            return;
        };
        BreakpointStore::global(cx).update(cx, |store, cx| {
            for &row in rows {
                f(store, &path, row, cx);
            }
        });
    }

    /// Adds a breakpoint on each row without one, removes each one there.
    fn toggle_breakpoints(&mut self, rows: &[usize], cx: &mut Context<Self>) {
        self.on_breakpoints(rows, cx, |s, p, row, cx| s.toggle(p, row, cx));
    }

    /// `debug/toggle-breakpoint`: on every caret's line.
    fn debug_toggle_breakpoint(
        &mut self,
        _: &DebugToggleBreakpoint,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let rows = self.caret_rows(cx);
        self.toggle_breakpoints(&rows, cx);
    }

    /// `debug/toggle-enabled-breakpoint`: disables or enables the caret
    /// lines' breakpoints.
    fn debug_toggle_enabled_breakpoint(
        &mut self,
        _: &DebugToggleEnabledBreakpoint,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let rows = self.caret_rows(cx);
        self.on_breakpoints(&rows, cx, |s, p, row, cx| s.toggle_enabled(p, row, cx));
    }

    /// `debug/remove-breakpoint`: removes the caret lines' breakpoints.
    fn debug_remove_breakpoint(
        &mut self,
        _: &DebugRemoveBreakpoint,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let rows = self.caret_rows(cx);
        self.on_breakpoints(&rows, cx, |s, p, row, cx| s.remove(p, row, cx));
    }

    /// A hover box over each breakpoint in view, carrying its tooltip
    /// ("Line breakpoint", its condition under it).
    fn render_breakpoint_tips(&mut self, cx: &mut Context<Self>) -> Vec<gpui::AnyElement> {
        if !self.options.show_breakpoints {
            return Vec::new();
        }
        let Some(path) = self.document.read(cx).path.clone() else {
            return Vec::new();
        };
        let list = BreakpointStore::global(cx).read(cx).in_file(&path).to_vec();
        let (left, width) = breakpoint_spot(&self.tm);
        let lh = self.line_height();
        let height = self.last_bounds.size.height;
        let sticky = lh * self.sticky_rows.len() as f32;
        let x = self.text_offset() + left;
        let menu_row = self.breakpoint_menu_row;
        list.into_iter()
            .filter(|b| Some(b.line) != menu_row)
            .filter(|b| {
                self.map
                    .rows
                    .get(b.line)
                    .is_some_and(|r| !r.segments.is_empty())
            })
            .filter_map(|b| {
                let y = self.map.top(self.map.display_row(b.line, 0)) - self.scroll_y;
                if y < sticky || y + lh > height {
                    return None;
                }
                let (title, detail) = b.tooltip();
                let tip = div()
                    .id(("breakpoint-tip", b.line))
                    .absolute()
                    .left(x)
                    .top(y)
                    .w(width)
                    .h(lh);
                Some(
                    match detail {
                        Some(detail) => tip.tooltip(Tooltip::with_detail(title, detail)),
                        None => tip.tooltip(Tooltip::text(title)),
                    }
                    .into_any_element(),
                )
            })
            .collect()
    }
}

/// A breakpoint in the Fleet gutter, a `d` circle at `centre`: filled when
/// enabled, grey when the session could not bind it, a ring when disabled
/// (its stroke 15 % of the circle, 1.5 px at 10: estimate).
fn paint_breakpoint(
    window: &mut Window,
    centre: Point<Pixels>,
    d: Pixels,
    look: Look,
    theme: &Theme,
) {
    let bounds = Bounds::new(centre - point(d / 2., d / 2.), size(d, d));
    let quad = match look {
        Look::Enabled => fill(bounds, theme.breakpoint),
        Look::Unverified => fill(bounds, theme.breakpoint_unverified),
        Look::Disabled => fill(bounds, gpui::transparent_black())
            .border_widths(d * 0.15)
            .border_color(theme.breakpoint),
    };
    window.paint_quad(quad.corner_radii(Corners::all(d / 2.)));
}

/// A line's wash on the Fleet skin (the current line, the execution
/// point): from `current_line_left` in from the island's edge `left` to
/// `right`, its left corners rounded (batch 13).
/// How long the caret glides (`editor.caretSmoothAnimation`): Fleet's Outline
/// caret was 97.6 % of its way 44 ms after its first moved frame and home
/// 44 ms later (M10 editor forms, frames 44 ms apart); an estimate.
const CARET_GLIDE_MS: f32 = 60.;

/// A caret's glide: where it left from, where it goes, since when.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Glide {
    from: (f32, f32),
    to: (f32, f32),
    start: std::time::Instant,
}

/// Fleet's ease out: fast at first, settling at the end.
fn ease_out(t: f32) -> f32 {
    let t = t.clamp(0., 1.);
    1. - (1. - t).powi(3)
}

/// Where the caret shows at `now` on its way to `target`, and the glide to
/// keep: a new target starts a glide from where the caret shows; the first
/// target (no glide yet) and an arrival show it in place.
fn glide_step(
    glide: Option<Glide>,
    target: (f32, f32),
    now: std::time::Instant,
) -> (Option<Glide>, (f32, f32)) {
    let at = |g: &Glide| {
        let t = now.saturating_duration_since(g.start).as_secs_f32() * 1000. / CARET_GLIDE_MS;
        let k = ease_out(t);
        (
            g.from.0 + (g.to.0 - g.from.0) * k,
            g.from.1 + (g.to.1 - g.from.1) * k,
        )
    };
    match glide {
        None => (
            Some(Glide {
                from: target,
                to: target,
                start: now,
            }),
            target,
        ),
        Some(g) if g.to == target => {
            let shown = at(&g);
            (Some(g), shown)
        }
        Some(g) => {
            let from = at(&g);
            (
                Some(Glide {
                    from,
                    to: target,
                    start: now,
                }),
                from,
            )
        }
    }
}

/// The rows Page Up and Page Down move the caret: the view's rows, a part
/// row counted (Fleet: 32 in a 696 px view of 22 px rows, M10 editor forms).
fn page_rows(height: f32, line_height: f32) -> usize {
    if line_height <= 0. {
        return 1;
    }
    ((height / line_height - 0.01).ceil() as usize).max(1)
}

/// The file status badge's box under the editor's top: in the middle of the
/// first line, so the current line's wash shows as much of the box's margin
/// above it as below (WEEP's own; Fleet's box is 6 under the top, off the
/// line's middle). A line lower than the box has it at the top.
fn file_status_top(size: f32, line_height: f32) -> f32 {
    ((line_height - size) / 2.).max(0.)
}

/// The island-coloured margin round the status badge's box, whose top is
/// `box_top` under the editor's: how far under the editor's top the margin
/// starts and how much of it lies above the box. It reaches the top while the
/// box is within `margin` of it, and is `margin` deep above the box past that
/// (a line much taller than the box: the margin was a pillar up to the top).
fn file_status_margin(box_top: f32, margin: f32) -> (f32, f32) {
    if box_top > margin {
        (box_top - margin, margin)
    } else {
        (0., box_top)
    }
}

fn jump_offset(height: Pixels, line: Pixels, preview: bool) -> Pixels {
    let anchor = if preview { GOTO_PREVIEW_ANCHOR } else { 0.5 };
    (height * anchor - line / 2.).max(px(0.))
}

/// Keep the target clear of pinned headers in a short preview.
fn preview_headers(target: Pixels, line: Pixels, limit: usize) -> usize {
    if target <= -line {
        return limit;
    }
    limit.min((target / line).floor() as usize)
}

fn line_wash(
    left: Pixels,
    right: Pixels,
    y: Pixels,
    lh: Pixels,
    tm: &TextMetrics,
) -> (Bounds<Pixels>, Corners<Pixels>) {
    let x = left + px(tm.current_line_left);
    let r = px(tm.current_line_radius);
    (
        Bounds::new(point(x, y), size((right - x).max(px(0.)), lh)),
        Corners {
            top_left: r,
            top_right: px(0.),
            bottom_right: px(0.),
            bottom_left: r,
        },
    )
}

/// The execution point line's wash: `debug.currentFrame`, at half strength
/// for a caller frame (estimate).
fn execution_wash(theme: &Theme, top: bool) -> Hsla {
    if top {
        theme.debug_current_frame
    } else {
        theme.debug_current_frame.opacity(0.5)
    }
}

impl Render for EditorView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.watch_smart_blur(window, cx);
        // M10: a file too big to read shows Fleet's empty state instead.
        if let Some(state) = self.render_big_file(window, cx) {
            return div().relative().size_full().child(state);
        }
        // M10: a running rename catches its keys first (`editor/rename.rs`).
        let editor = div()
            .relative()
            .size_full()
            .child(self.render_editor(window, cx));
        self.wrap_for_rename(editor, cx)
    }
}

impl EditorView {
    fn render_editor(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tui = (Skin::current(cx) == Skin::Tui).then(|| Cell::current(cx));
        let (status_popup, problems) = match tui {
            Some(cell) => (
                self.render_status_popup_tui(cell, cx),
                self.render_problems_tui(cell, window, cx),
            ),
            None => (
                self.render_status_popup(cx),
                self.render_problems(window, cx),
            ),
        };
        let smart = match self.rename {
            Some(_) => Vec::new(),
            None => self.render_smart(window, cx),
        };
        let breakpoint_tips = self.render_breakpoint_tips(cx);
        let mark_tips = self.render_mark_tips(cx);
        let bookmark_tips = self.render_bookmark_tips(cx);
        let expansion = self.render_macro_expansion(window, cx);
        let read_only_card = self.render_read_only_hint(window, cx);
        let marker_chips = self.render_marker_chips(window, cx);
        let md_table = self.render_md_table(window, cx);
        let md_select = self.render_md_select(window, cx);
        // The badge, the widget and the hover tooltip come after the
        // element, so they paint over its washes.
        div()
            .relative()
            .children(status_popup)
            .key_context(if self.quick_fixes_open() {
                "Editor QuickFixes"
            } else {
                "Editor"
            })
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(Self::toggle_quick_fixes_preview))
            .on_action(cx.listener(Self::go_to_next_problem))
            .on_action(cx.listener(Self::go_to_previous_problem))
            .on_action(cx.listener(Self::smart_move_up))
            .on_action(cx.listener(Self::smart_move_down))
            .on_action(cx.listener(Self::move_left))
            .on_action(cx.listener(Self::move_right))
            .on_action(cx.listener(Self::select_up))
            .on_action(cx.listener(Self::select_down))
            .on_action(cx.listener(Self::select_left))
            .on_action(cx.listener(Self::select_right))
            .on_action(cx.listener(Self::home))
            .on_action(cx.listener(Self::end))
            .on_action(cx.listener(Self::select_home))
            .on_action(cx.listener(Self::select_end))
            .on_action(cx.listener(Self::smart_page_up))
            .on_action(cx.listener(Self::smart_page_down))
            .on_action(cx.listener(Self::select_page_up))
            .on_action(cx.listener(Self::select_page_down))
            .on_action(cx.listener(Self::doc_start))
            .on_action(cx.listener(Self::doc_end))
            .on_action(cx.listener(Self::select_doc_start))
            .on_action(cx.listener(Self::select_doc_end))
            .on_action(cx.listener(Self::word_left))
            .on_action(cx.listener(Self::word_right))
            .on_action(cx.listener(Self::select_word_left))
            .on_action(cx.listener(Self::select_word_right))
            .on_action(cx.listener(Self::backspace))
            .on_action(cx.listener(Self::delete))
            .on_action(cx.listener(Self::delete_word_backward))
            .on_action(cx.listener(Self::delete_word_forward))
            .on_action(cx.listener(Self::delete_to_line_start))
            .on_action(cx.listener(Self::delete_to_line_end))
            .on_action(cx.listener(Self::next_symbol))
            .on_action(cx.listener(Self::previous_symbol))
            .on_action(cx.listener(Self::delete_line))
            .on_action(cx.listener(Self::duplicate_line))
            .on_action(cx.listener(Self::move_line_up))
            .on_action(cx.listener(Self::move_line_down))
            .on_action(cx.listener(Self::smart_newline))
            .on_action(cx.listener(Self::newline_below))
            .on_action(cx.listener(Self::newline_above))
            .on_action(cx.listener(Self::smart_tab))
            .on_action(cx.listener(Self::snippet_outdent))
            .on_action(cx.listener(Self::next_placeholder))
            .on_action(cx.listener(Self::previous_placeholder))
            .on_action(cx.listener(Self::drop_placeholder))
            .on_action(cx.listener(Self::insert_snippet_at_prefix))
            .on_action(cx.listener(Self::undo))
            .on_action(cx.listener(Self::redo))
            .on_action(cx.listener(Self::copy))
            .on_action(cx.listener(Self::cut))
            .on_action(cx.listener(Self::paste))
            .on_action(cx.listener(Self::select_all))
            .on_action(cx.listener(Self::comment_line))
            .on_action(cx.listener(Self::complete_statement))
            .on_action(cx.listener(Self::comment_block))
            .on_action(cx.listener(Self::join_lines))
            .on_action(cx.listener(Self::toggle_soft_wrap))
            .on_action(cx.listener(Self::toggle_case))
            .on_action(cx.listener(Self::smart_cancel))
            .on_action(cx.listener(Self::add_caret_above))
            .on_action(cx.listener(Self::add_caret_below))
            .on_action(cx.listener(Self::add_carets_to_line_ends))
            .on_action(cx.listener(Self::select_next_occurrence))
            .on_action(cx.listener(Self::select_all_occurrences))
            .on_action(cx.listener(Self::unselect_occurrence))
            .on_action(cx.listener(Self::expand_selection))
            .on_action(cx.listener(Self::shrink_selection))
            .on_action(cx.listener(Self::move_to_matching_bracket))
            .on_action(cx.listener(Self::collapse_folding))
            .on_action(cx.listener(Self::expand_folding))
            .on_action(cx.listener(Self::debug_toggle_breakpoint))
            .on_action(cx.listener(Self::debug_toggle_enabled_breakpoint))
            .on_action(cx.listener(Self::debug_remove_breakpoint))
            .on_action(cx.listener(Self::toggle_bookmark))
            .map(|d| Self::bookmark_mnemonic_actions(d, cx))
            .size_full()
            .child(EditorElement {
                editor: cx.entity(),
            })
            .children(self.render_interline(cx))
            .children(breakpoint_tips)
            .children(mark_tips)
            .children(bookmark_tips)
            .children(problems)
            .children(smart)
            .children(expansion)
            .children(read_only_card)
            .children(marker_chips)
            .children(md_table)
            .children(md_select)
    }
}

// ---- line display ---------------------------------------------------------

/// A source line (or a wrapped segment of one) made ready for the shaper:
/// tabs expanded to spaces, with the maps between source chars and display
/// bytes both ways. Inlay hints are in the text too (see `inlay`); every
/// map is plain without them.
#[derive(Clone)]
pub(crate) struct DisplayLine {
    text: String,
    /// Display byte offset of each source char, plus one past the end
    /// (after the hints there).
    char_to_display: Vec<usize>,
    /// Source byte offset of each source char, plus one past the end.
    char_to_source: Vec<usize>,
    /// Display byte ranges of the tabs, for the whitespace glyphs.
    tabs: Vec<Range<usize>>,
    hints: Vec<inlay::HintSpan>,
    hint_color: Hsla,
    /// Display byte ranges of the marks of folded link addresses
    /// (`link_fold`).
    marks: Vec<Range<usize>>,
}

impl DisplayLine {
    pub(crate) fn new(source: &str) -> Self {
        DisplayLine::with_start_column(source, 0, weep_text::TAB_WIDTH)
    }

    /// `source` starts at display column `start_column` (a wrapped segment),
    /// so its tabs expand to the right stops.
    fn with_start_column(source: &str, start_column: usize, tab_width: usize) -> Self {
        DisplayLine::with_hints(source, start_column, tab_width, &[], 0)
    }

    /// With `hints` (sorted) at their chars, `source`'s first being `first`
    /// of its row. Tabs are as wide as without them.
    fn with_hints(
        source: &str,
        start_column: usize,
        tab_width: usize,
        hints: &[inlay::LineHint],
        first: usize,
    ) -> Self {
        DisplayLine::with_hidden(source, start_column, tab_width, hints, first, &[])
    }

    /// `with_hints`, the row's folded link addresses `hidden` drawn as
    /// their marks (`link_fold`): an address's first char is the mark, the
    /// others no text at all, their places the mark's far side.
    fn with_hidden(
        source: &str,
        start_column: usize,
        tab_width: usize,
        mut hints: &[inlay::LineHint],
        first: usize,
        hidden: &[link_fold::Fold],
    ) -> Self {
        let tab_width = tab_width.max(1);
        let mut text = String::with_capacity(source.len());
        let mut char_to_display = Vec::with_capacity(source.len() + 1);
        let mut char_to_source = Vec::with_capacity(source.len() + 1);
        let mut tabs = Vec::new();
        let mut spans = Vec::new();
        let mut marks = Vec::new();
        let mut column = start_column;
        for (byte, c) in source.char_indices() {
            if !hints.is_empty() {
                let at = first + char_to_display.len();
                inlay::put_hints(&mut text, &mut spans, &mut hints, at, first);
            }
            let at = first + char_to_display.len();
            char_to_display.push(text.len());
            char_to_source.push(byte);
            if let Some(fold) = link_fold::fold_at(hidden, at) {
                if fold.start == at {
                    let start = text.len();
                    text.push(link_fold::MARK);
                    marks.push(start..text.len());
                    column += 1;
                }
                continue;
            }
            if c == '\t' {
                let width = tab_width - column % tab_width;
                let start = text.len();
                text.extend(std::iter::repeat_n(' ', width));
                tabs.push(start..text.len());
                column += width;
            } else {
                text.push(c);
                column += 1;
            }
        }
        let end = first + char_to_display.len();
        inlay::put_hints(&mut text, &mut spans, &mut hints, end, first);
        char_to_display.push(text.len());
        char_to_source.push(source.len());
        DisplayLine {
            text,
            char_to_display,
            char_to_source,
            tabs,
            hints: spans,
            hint_color: Hsla::default(),
            marks,
        }
    }

    /// Where the caret before a char is (with hints there, `inlay`).
    pub(crate) fn display_byte_for_char(&self, column: usize) -> usize {
        let column = column.min(self.char_to_display.len() - 1);
        self.caret_by_hints(column)
            .unwrap_or(self.char_to_display[column])
    }

    /// The char at a display byte; a hint, its ends too, is the one it is at.
    pub(crate) fn char_for_display_byte(&self, byte: usize) -> usize {
        if let Some(column) = self.column_by_hints(byte) {
            return column;
        }
        match self.char_to_display.binary_search(&byte) {
            // Past a folded address's mark: the char after the address.
            Ok(i) => {
                i + self.char_to_display[i + 1..]
                    .iter()
                    .take_while(|b| **b == byte)
                    .count()
            }
            Err(i) => i.saturating_sub(1),
        }
    }

    fn display_byte_for_source_byte(&self, source_byte: usize) -> usize {
        match self.char_to_source.binary_search(&source_byte) {
            Ok(i) => self.char_to_display[i],
            Err(i) => self.char_to_display[i.min(self.char_to_display.len() - 1)],
        }
    }
}

fn editor_font(weight: FontWeight, italic: bool, theme: &Theme, options: &ViewOptions) -> Font {
    Font {
        family: theme.mono_font.clone(),
        features: options.font_features(),
        fallbacks: None,
        weight,
        style: if italic {
            FontStyle::Italic
        } else {
            FontStyle::Normal
        },
    }
}

pub(crate) fn expand_tabs<'a>(
    source: &str,
    tab_width: usize,
    ranges: impl Iterator<Item = &'a mut Range<usize>>,
) -> String {
    if !source.contains('\t') {
        return source.to_owned();
    }
    let line = DisplayLine::with_start_column(source, 0, tab_width);
    for r in ranges {
        *r = line.display_byte_for_source_byte(r.start)..line.display_byte_for_source_byte(r.end);
    }
    line.text
}

pub(crate) fn expand_ranges<'a>(source: &str, ranges: impl Iterator<Item = &'a mut Range<usize>>) {
    if source.contains('\t') {
        expand_tabs(source, weep_text::TAB_WIDTH, ranges);
    }
}

pub(crate) fn expanded_text(source: &str) -> String {
    expand_tabs(source, weep_text::TAB_WIDTH, std::iter::empty())
}

impl ViewOptions {
    pub(crate) fn current(cx: &App) -> Self {
        Self::from(&cx.global::<AppSettings>().settings)
    }

    pub(crate) fn styled_line(
        &self,
        source: &str,
        spans: &[(Range<usize>, &'static str)],
        theme: &Theme,
    ) -> (String, Vec<TextRun>) {
        let line = DisplayLine::new(source);
        let runs = line_runs(&line, spans, theme, self);
        (line.text, runs)
    }
}

/// A source line as a view outside the editor element draws it (the Changed
/// Files tab): tabs expanded, with the highlight runs for `spans` (in source
/// bytes relative to the line's start).
pub fn styled_line(
    source: &str,
    spans: &[(Range<usize>, &'static str)],
    theme: &Theme,
    cx: &App,
) -> (String, Vec<TextRun>) {
    ViewOptions::current(cx).styled_line(source, spans, theme)
}

/// Shapes one display line. `spans` are the highlight spans that overlap
/// the line, in source bytes relative to the line's start. Its hints'
/// pixel gaps are in the glyphs' places (`inlay::pad_layout`), so every x
/// read from it has them.
fn shape_display_line(
    line: &DisplayLine,
    spans: &[(Range<usize>, &'static str)],
    theme: &Theme,
    font_size: f32,
    options: &ViewOptions,
    window: &mut Window,
) -> ShapedLine {
    let runs = line_runs(line, spans, theme, options);
    let mut shaped = window.text_system().shape_line(
        SharedString::from(line.text.clone()),
        px(font_size),
        &runs,
        None,
    );
    inlay::pad_layout(&mut shaped, line);
    shaped
}

/// The text runs of a display line: the plain editor font, with each
/// highlight span's colour, weight, style and underline.
fn line_runs(
    line: &DisplayLine,
    spans: &[(Range<usize>, &'static str)],
    theme: &Theme,
    options: &ViewOptions,
) -> Vec<TextRun> {
    let base_weight = FontWeight(options.font_weight);
    let plain = editor_font(base_weight, false, theme, options);
    let mut runs: Vec<TextRun> = Vec::new();
    let mut cursor = 0;
    // A run's underline and strike line, each in its colour.
    type Lines = (Option<Hsla>, Option<Hsla>);
    let push = |runs: &mut Vec<TextRun>, len: usize, font: Font, color: Hsla, lines: Lines| {
        if len == 0 {
            return;
        }
        runs.push(TextRun {
            len,
            font,
            color,
            background_color: None,
            underline: lines.0.map(|color| gpui::UnderlineStyle {
                thickness: px(1.),
                color: Some(color),
                wavy: false,
            }),
            strikethrough: lines.1.map(|color| gpui::StrikethroughStyle {
                thickness: px(1.),
                color: Some(color),
            }),
        });
    };
    for (range, attribute) in spans {
        let start = line.display_byte_for_source_byte(range.start).max(cursor);
        let end = line
            .display_byte_for_source_byte(range.end)
            .min(line.text.len());
        if end <= start {
            continue;
        }
        push(
            &mut runs,
            start - cursor,
            plain.clone(),
            theme.editor_text,
            (None, None),
        );
        // A key may be several (`markup.bold+markup.italic`).
        let style = theme.syntax_mixed(attribute);
        let style = style.as_ref();
        let color = style.and_then(|s| s.color).unwrap_or(theme.editor_text);
        let font = match style {
            Some(s) => {
                let weight = if s.weight == FontWeight::NORMAL {
                    base_weight
                } else {
                    s.weight
                };
                editor_font(weight, s.italic, theme, options)
            }
            None => plain.clone(),
        };
        let lines = style.map_or((None, None), |s| {
            let underline = s.underline.or(s.underlined.then_some(color));
            (underline, s.strikethrough.map(|c| c.unwrap_or(color)))
        });
        push(&mut runs, end - start, font, color, lines);
        cursor = end;
    }
    push(
        &mut runs,
        line.text.len() - cursor,
        plain.clone(),
        theme.editor_text,
        (None, None),
    );
    if runs.is_empty() {
        runs.push(TextRun {
            len: 0,
            font: plain.clone(),
            color: theme.editor_text,
            background_color: None,
            underline: None,
            strikethrough: None,
        });
    }
    // A folded link address's mark, in the colours of a folded block's.
    let runs = link_fold::style_marks(runs, &line.marks, |len| TextRun {
        len,
        font: plain.clone(),
        color: theme.folded_mark_text,
        background_color: Some(theme.folded_mark_bg),
        underline: None,
        strikethrough: None,
    });
    if line.hints.is_empty() {
        return runs;
    }
    // Italic in both skins: another font, so a hint and the text beside it
    // never join in a ligature.
    inlay::style_hints(runs, &line.hints, |len| TextRun {
        len,
        font: editor_font(base_weight, true, theme, options),
        color: line.hint_color,
        background_color: None,
        underline: None,
        strikethrough: None,
    })
}

/// A glyph painted on its own (the whitespace dots and arrows, the folded mark).
fn shape_glyph(
    text: &str,
    color: Hsla,
    theme: &Theme,
    font_size: f32,
    options: &ViewOptions,
    window: &mut Window,
) -> ShapedLine {
    let text = SharedString::from(text.to_string());
    window.text_system().shape_line(
        text.clone(),
        px(font_size),
        &[TextRun {
            len: text.len(),
            font: editor_font(FontWeight(options.font_weight), false, theme, options),
            color,
            background_color: None,
            underline: None,
            strikethrough: None,
        }],
        None,
    )
}

/// Vim's `~` at `x` on each row in view past the text's last (vim mode's
/// overscroll, `EditorView::overscroll`); nothing with vim mode off.
fn paint_end_marks(
    prepaint: &Prepaint,
    bounds: Bounds<Pixels>,
    x: Pixels,
    lh: Pixels,
    window: &mut Window,
    cx: &mut App,
) {
    let Some(mark) = &prepaint.end_mark else {
        return;
    };
    let bottom = bounds.origin.y + bounds.size.height;
    for display in prepaint.total_rows.. {
        let y = bounds.origin.y + prepaint.map.top(display) - prepaint.scroll_y;
        if y >= bottom {
            break;
        }
        if y + lh > bounds.origin.y {
            let _ = mark.paint(point(x, y), lh, TextAlign::Left, None, window, cx);
        }
    }
}

pub struct EditorElement {
    editor: Entity<EditorView>,
}

/// The highlight spans overlapping one row, in source bytes from its start.
type LineSpans = Vec<(Range<usize>, &'static str)>;

/// The bytes of the buffer rows display rows `displayed` show, as sorted
/// runs of whole rows (line breaks included): consecutive rows join, a
/// folded block's hidden rows split them.
fn shown_byte_runs(
    map: &DisplayMap,
    buffer: &Buffer,
    displayed: Range<usize>,
) -> Vec<Range<usize>> {
    let lines = buffer.line_count();
    let row_bytes = |row: usize| {
        let start = buffer.line_to_byte(row);
        let end = if row + 1 < lines {
            buffer.line_to_byte(row + 1)
        } else {
            buffer.rope().len_bytes()
        };
        start..end
    };
    let mut runs: Vec<Range<usize>> = Vec::new();
    let mut last_row = None;
    for d in displayed {
        let (row, _) = map.at(d);
        if row >= lines || last_row == Some(row) {
            continue;
        }
        last_row = Some(row);
        let bytes = row_bytes(row);
        match runs.last_mut() {
            Some(run) if run.end == bytes.start => run.end = bytes.end,
            Some(run) if run.end > bytes.start => {}
            _ => runs.push(bytes),
        }
    }
    runs
}

/// A highlighted stretch of a row, in display bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum BoxKind {
    /// A Markdown code span, washed in its key's background
    /// (`weep.markup.code.span`).
    CodeSpan,
    Occurrence,
    /// Another match of the selected text (VS Code's selection highlight,
    /// `weep.editor.highlightStyle`).
    SelectionMatch,
    /// Another occurrence of the symbol being renamed, as the server has it.
    RenameEntry,
    Bracket,
    SearchMatch,
    /// A problem's underline (`problem.error`, `.warning`, `.warning.weak`, `.info`).
    Problem(Severity),
    /// M9: a span related to a problem (`annotations::SpanLabel`): a thin
    /// underline in its severity's colour, dotted on the tui grid.
    Related(Severity),
    /// M10: a snippet session's tabstop, framed; `true` for the current one.
    Snippet(bool),
    /// M10: the name being renamed, framed over the rows
    /// (`rename::paint_rename`).
    Rename,
    /// A markup tag's name, underlined in its own colour
    /// (`weep.editor.underlineTags`).
    Tag,
    /// The web pack: a colour written in the text
    /// (`annotations::ColourSwatch`), underlined in itself: red, green,
    /// blue and alpha.
    Colour([u8; 4]),
    /// A misspelled word (Fleet's spellchecker): `problem.info`'s 1 px
    /// line, lower than a problem's.
    Typo,
    /// The proofreader's and the spellchecker's lines in the IDEs' form
    /// (`weep.editor.corner` "ide"): a wave or bold dots in its own colour.
    Proof(Proof),
}

/// What the IDEs' form underlines of prose, each in its own line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Proof {
    /// A green wave.
    Typo,
    /// A red wave.
    Grammar,
    /// Bold blue dots.
    Style,
}

impl BoxKind {
    /// A line under the text, drawn over the selections so it shows on
    /// selected text.
    fn is_underline(&self) -> bool {
        matches!(
            self,
            BoxKind::Problem(_)
                | BoxKind::Related(_)
                | BoxKind::Colour(_)
                | BoxKind::Tag
                | BoxKind::Typo
                | BoxKind::Proof(_)
        )
    }
}

/// A Markdown code span's wash, from its key.
fn code_span_bg(theme: &Theme) -> Hsla {
    theme
        .syntax(weep_syntax::MARKDOWN_CODE_SPAN)
        .and_then(|s| s.background)
        .unwrap_or(theme.occurrence_bg)
}

/// A proofreader's line in the IDEs' form from `x0` to `x1`, its bottom at
/// `bottom`: a wave `t` thick for a typo or a grammar error, bold dots for
/// a style suggestion (the IntelliJ Platform's `WAVE` and
/// `BOLD_DOTTED_LINE`).
fn paint_proof_line(
    proof: Proof,
    x0: Pixels,
    x1: Pixels,
    bottom: Pixels,
    t: Pixels,
    theme: &Theme,
    window: &mut Window,
) {
    let color = match proof {
        Proof::Typo => theme.proof_typo,
        Proof::Grammar => theme.proof_grammar,
        Proof::Style => theme.proof_style,
    };
    if proof == Proof::Style {
        // Dots as wide as they are thick, a dot apart.
        let mut x = x0;
        while x < x1 {
            window.paint_quad(fill(
                Bounds::new(point(x, bottom - t), size(t.min(x1 - x), t)),
                color,
            ));
            x += t * 2.;
        }
        return;
    }
    window.paint_underline(
        point(x0, bottom - t * 2.),
        x1 - x0,
        &gpui::UnderlineStyle {
            thickness: t / 2.,
            color: Some(color),
            wavy: true,
        },
    );
}

/// A swatch's bytes as the colour it is painted in.
fn swatch_color(rgba: [u8; 4]) -> Hsla {
    let [r, g, b, a] = rgba.map(|part| f32::from(part) / 255.);
    Hsla::from(gpui::Rgba { r, g, b, a })
}

/// The folded mark on a head row: the display byte it sits after, and the
/// tail of the block's last row shaped after it.
struct FoldedMarkLayout {
    at: usize,
    mark: ShapedLine,
    tail: ShapedLine,
}

/// One row's piece of an indent guide.
struct IndentGuide {
    /// The column it stands at, in character cells from the text start.
    col: f32,
    /// The caret block's guide (`editor.indentGuide.current`).
    current: bool,
    /// Dashed (Fleet's guide beside a block of statements no declaration
    /// owns, `Fold::dashed`): how many display rows the block starts above
    /// this one, so its dashes keep their place from the block's top.
    dashed: Option<usize>,
}

struct LaidOutRow {
    row: usize,
    /// The display row it is painted on (an interline block's rows have none).
    display: usize,
    /// The chars of the row this display row shows.
    cols: Range<usize>,
    line: DisplayLine,
    shaped: ShapedLine,
    number: Option<ShapedLine>,
    boxes: Vec<(Range<usize>, BoxKind)>,
    /// The row's indent guides.
    guides: Vec<IndentGuide>,
    /// A fold chevron: open, or folded.
    chevron: Option<bool>,
    /// The row carries a run icon (`run_rows`).
    run_icon: bool,
    /// M9: the row's gutter mark (none beside a run icon), the notes after
    /// its last glyph with their x from the row's text start, and its
    /// coverage stripe (`editor/annotate.rs`).
    mark: Option<crate::annotations::MarkKind>,
    /// M12: the row carries a bookmark (first segment only).
    bookmark: bool,
    /// The bookmark's mnemonic, drawn in the icon's place.
    mnemonic: Option<char>,
    end_note: Option<(Pixels, ShapedLine)>,
    coverage: Option<crate::annotations::Covered>,
    folded: Option<FoldedMarkLayout>,
    /// Display byte offsets of the spaces, for the whitespace dots.
    spaces: Vec<usize>,
    /// Display byte offsets of the tabs that show their arrow.
    tab_marks: Vec<usize>,
    continuation: bool,
    /// How far right of the text's left a continuation row's text starts:
    /// its line's indent and the wrap indent (0 on a line's first row).
    wrap_x: f32,
    /// The row goes on on the next display row.
    continues: bool,
    /// The soft wrap's marks the row shows: before its text, after it.
    wrap_marks: (bool, bool),
    /// The blame column's bar colour for this row and, on a chunk's first
    /// row, its label.
    blame: Option<BlameLayout>,
}

struct BlameLayout {
    date: Option<ShapedLine>,
    author: Option<ShapedLine>,
    color: Hsla,
}

/// One sticky line: a block head pinned to the top.
struct StickyLayout {
    row: usize,
    shaped: ShapedLine,
    number: Option<ShapedLine>,
}

pub struct Prepaint {
    hitbox: Hitbox,
    line_wash: Option<Hsla>,
    rows: Vec<LaidOutRow>,
    scroll_y: Pixels,
    scroll_x: Pixels,
    /// Every selection, its head's point first.
    selections: Vec<(Selection, TextPoint)>,
    /// Vim's visual block: the selections (one a row) drawn as one shape.
    block_selection: bool,
    cursor: TextPoint,
    focused: bool,
    caret_visible: bool,
    total_rows: usize,
    /// The room scrolled past the last row, and with vim mode on the `~`
    /// each row of it starts with.
    overscroll: Pixels,
    end_mark: Option<ShapedLine>,
    tm: TextMetrics,
    options: ViewOptions,
    /// One space's advance, for guide columns past a line's end.
    space_width: Pixels,
    /// Rows that get a scrollbar mark: search matches, and the problems'.
    mark_rows: Vec<usize>,
    caret_mark_rows: Vec<usize>,
    problem_mark_rows: Vec<(usize, Severity)>,
    text_offset: Pixels,
    sticky: Vec<StickyLayout>,
    space_glyph: Option<ShapedLine>,
    tab_glyph: Option<ShapedLine>,
    hovered_row: Option<usize>,
    gutter_hovered: bool,
    /// The display map the rows were laid out by (their places).
    map: DisplayMap,
    lenses: Vec<LensLayout>,
    /// M8: the file's breakpoints (row, form) and the execution point's
    /// row with whether it is the top frame.
    breakpoints: Vec<(usize, Look)>,
    execution: Option<(usize, bool)>,
    /// M10: the inline rename's pill.
    rename_pill: Option<rename::Pill>,
}

impl Prepaint {
    /// The breakpoint on a row's first segment.
    fn breakpoint_on(&self, laid: &LaidOutRow) -> Option<Look> {
        if laid.continuation {
            return None;
        }
        self.breakpoints
            .iter()
            .find(|(r, _)| *r == laid.row)
            .map(|(_, look)| *look)
    }

    /// The execution point on a row (any segment), and whether it is the
    /// top frame.
    fn execution_on(&self, laid: &LaidOutRow) -> Option<bool> {
        self.execution
            .filter(|(r, _)| *r == laid.row)
            .map(|(_, top)| top)
    }
}

/// A code vision row in view: its display row and each lens's title with
/// its x from the text's left (the line's first non-blank column on).
struct LensLayout {
    display: usize,
    entries: Vec<(Pixels, ShapedLine)>,
}

impl Element for EditorElement {
    type RequestLayoutState = ();
    type PrepaintState = Prepaint;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let mut style = Style::default();
        style.size.width = relative(1.).into();
        style.size.height = relative(1.).into();
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        let hitbox = window.insert_hitbox(bounds, HitboxBehavior::Normal);
        let theme = cx.global::<Theme>().clone();
        // M10: a file's view follows its workspace's settings (its
        // own settings file over the user's).
        let path = self.editor.read(cx).path(cx);
        let language = self.editor.read(cx).language(cx);
        let mut options = ViewOptions::for_file(
            match &path {
                Some(path) => crate::settings::for_path(cx, path),
                None => &cx.global::<AppSettings>().settings,
            },
            language,
        );
        if let Some(wrap) = self.editor.read(cx).soft_wrap_override {
            options.soft_wrap = wrap;
        }
        if self.editor.read(cx).bare {
            options.file_status = false;
            options.scrollbar_marks = false;
            options.inline_problems = false;
            options.gutter_marks = false;
            options.coverage = false;
        }
        let embed = self.editor.read(cx).embed.clone();
        let viewport = if embed.is_some() {
            window.content_mask().bounds
        } else {
            bounds
        };
        if embed.is_some() {
            embed::embed_options(&mut options);
        }
        // Vim's `number` and `relativenumber` (`editor/vim.rs`).
        (options.line_numbers, options.caret_number_zero) = self
            .editor
            .read(cx)
            .vim_line_numbers(options.line_numbers, cx);
        let mut tm = TextMetrics::zoomed(cx, self.editor.read(cx).text_zoom);
        let lines = self.editor.read(cx).document.read(cx).buffer.line_count();
        if tm.cell.is_some() {
            // The tui gutter is sized by the line count's digits.
            tm = tm.with_digits(gutter_digits(
                lines,
                options.line_numbers != LineNumbers::Off,
            ));
        }
        let space_width = match tm.cell {
            // A column of the tui grid is the cell, exactly.
            Some(cell) => px(cell.w),
            None => {
                shape_display_line(
                    &DisplayLine::new(" "),
                    &[],
                    &theme,
                    tm.font_size,
                    &options,
                    window,
                )
                .width
            }
        };
        let goto_preview = self.editor.read(cx).goto_preview && tm.cell.is_none();
        if tm.cell.is_none() {
            // Fleet's gutter holds the line count's digits in the editor font.
            tm = tm.with_number_column(gutter_digits(lines, true), f32::from(space_width));
            if goto_preview {
                options.foldings = false;
                options.bookmarks = false;
                options.show_breakpoints = false;
                let m = cx.global::<Metrics>();
                tm.gutter_width = tm.gutter_number_right + m.goto_preview_number_gap;
                tm.occurrence_radius = tm.current_line_radius;
                tm.occurrence_inset = 0.;
            }
        }
        if let Some(embed) = &embed {
            tm = embed::embed_metrics(tm, embed, self.editor.read(cx).read_only);
        }
        // The marks at a soft wrap: a column before a continuation row's
        // text (in the wrap indent, so every mapping follows) and what the
        // free width at the right cannot hold of the end mark.
        let mark_room = wrap_marks::room(
            options.wrap_marks,
            options.soft_wrap,
            f32::from(space_width),
            tm.wrap_reserve,
            // Clear of the whole strip the bar's marks are drawn in, not
            // only of its thumb.
            if tm.scrollbar_thumb > 0. {
                crate::scrollbar::zone(tm.scrollbar_thumb, cx.global::<Metrics>())
                    .max(tm.scrollbar_mark_width)
            } else {
                0.
            },
        );
        tm.wrap_indent += mark_room.start;
        tm.wrap_reserve += mark_room.end;
        tm.wrap_mark = mark_room.start;
        // The blame column follows its text (M10 git pass): laid out before
        // the view reads its text offset.
        let blame_now = blame::now();
        let blame_column = self.editor.read(cx).blame.clone().map(|lines| {
            let setting = match tm.cell {
                Some(cell) => blame::Setting {
                    font: editor_font(FontWeight(options.font_weight), false, &theme, &options),
                    size: px(cell.font_size),
                    color: theme.text_tertiary,
                    cell_w: Some(cell.w),
                    text_x: 0.,
                    author_gap: 0.,
                    text_end: 0.,
                },
                None => blame::Setting {
                    font: theme.ui_font.clone(),
                    size: window.rem_size(),
                    color: theme.text_tertiary,
                    cell_w: None,
                    text_x: tm.blame_text_x,
                    author_gap: tm.blame_author_gap,
                    text_end: tm.blame_text_end,
                },
            };
            blame::column(&lines, blame_now, &setting, window)
        });
        if let Some(column) = &blame_column {
            tm.blame_width = column.width;
            tm.blame_date_width = column.date_width;
            tm.blame_author_x = column.author_x;
        }
        let settings = cx.global::<AppSettings>().settings.clone();
        let lh = px(tm.line_height);
        let focused = self.editor.read(cx).focus_handle.is_focused(window);
        if embed.is_some() && !focused {
            // Fleet's result pane shows the caret's line only while it has
            // the focus (merge-03 against merge-08).
            options.active_line = false;
        }
        // Vim mode: the mode's caret (`editor/vim.rs`).
        if let Some((shape, blink)) = self.editor.read(cx).vim_caret(options.caret_blink, cx) {
            options.caret_shape = shape;
            options.caret_blink = blink;
        }
        // Carried text: the caret where it would land stays lit.
        if self.editor.read(cx).carries_text() {
            options.caret_blink = false;
        }
        let line_wash = self.editor.read(cx).line_wash;
        let (
            document,
            selections,
            cursor,
            scroll_y,
            scroll_x,
            occurrences,
            mut search,
            search_marks,
            folds,
            caret_visible,
            text_offset,
            hovered,
            gutter_hovered,
        ) = self.editor.update(cx, |editor, cx| {
            // A zoom or font change keeps the same first line in view.
            if editor.tm != tm {
                // A new view's map has no rows' height yet (and the gutter
                // its line count gives can differ from `new`'s). Scrolled
                // into the find bar's band, the band's offset stays as it is.
                let above = editor.scroll_y.min(px(0.));
                let first = editor.map.row_at(editor.scroll_y);
                let height = editor.map.height(first);
                let into = if height > px(0.) {
                    (editor.scroll_y - editor.map.top(first)) / height
                } else {
                    0.
                };
                editor.tm = tm;
                // What the view's own render reads from the metrics (the
                // status badge's place on the first line, the "ide"
                // corner's row and with it the scroll bar's top) was laid
                // out before this, from the last frame's: one more frame.
                // A zoom step left the badge a few pixels off until
                // something else repainted (the quiet test of 2026-12-24).
                crate::skin::redraw(window);
                editor.map.lh = tm.line_height;
                editor.map.lens_h = tm.code_vision_height;
                editor.scroll_y = if above < px(0.) {
                    above
                } else {
                    editor.map.top(first) + editor.map.height(first) * into
                };
            }
            editor.space_px = space_width;
            editor.vim_frame(cx);
            if editor.options != options {
                let blink_changed = editor.options.caret_blink != options.caret_blink;
                editor.options = options.clone();
                if blink_changed {
                    editor.restart_blink(cx);
                }
            }
            editor.last_bounds = bounds;
            editor.page_height = bounds.size.height.min(viewport.size.height);
            if editor.center_pending && bounds.size.height > px(0.) {
                editor.center_pending = false;
                editor.center_cursor_always(cx);
            }
            editor
                .document
                .update(cx, |doc, _| doc.refresh_indent(&settings));
            editor.sync_map(cx);
            let max = editor.max_scroll_y(cx);
            // A wheel notch's glide moves on by this frame's time, and asks
            // for the next while it is under way.
            if editor.wheel_advance(max, cx) {
                window.request_animation_frame();
            }
            if editor.scroll_y > max {
                editor.scroll_y = max;
            }
            let reveal_x = std::mem::take(&mut editor.reveal_x);
            if !editor.scrolls_sideways() {
                editor.scroll_x = px(0.);
            } else if reveal_x && bounds.size.width > px(0.) {
                editor.reveal_caret_x(window, cx);
            }
            if let Some(cell) = tm.cell {
                // The tui grid scrolls by whole rows and columns, whatever
                // moved it (the caret, a jump, a page).
                let max_rows = (max / px(cell.h)).ceil();
                let row = (editor.scroll_y / px(cell.h)).round().min(max_rows);
                editor.scroll_y = px(cell.h) * row.max(0.);
                editor.scroll_x = px(snap_to(f32::from(editor.scroll_x), cell.w));
            }
            let (cursor, selections) = editor.with_buffer(cx, |c, b| {
                (
                    c.cursor_point(b),
                    c.selections()
                        .into_iter()
                        .map(|s| (s, b.offset_to_point(s.head)))
                        .collect::<Vec<_>>(),
                )
            });
            // Vim's visual mode: the block carets on the chars they cover.
            let selections = match editor.vim_caret_offsets(cx) {
                Some(carets) if !carets.is_empty() => {
                    let b = &editor.document.read(cx).buffer;
                    selections
                        .into_iter()
                        .enumerate()
                        .map(|(i, (s, _))| (s, b.offset_to_point(carets[i.min(carets.len() - 1)])))
                        .collect()
                }
                _ => selections,
            };
            // Carried text: a caret where it would land.
            let selections = match editor.text_drop() {
                Some(drop) => {
                    let b = &editor.document.read(cx).buffer;
                    let mut selections = selections;
                    selections.push((weep_text::Selection::caret(drop), b.offset_to_point(drop)));
                    selections
                }
                None => selections,
            };
            // A rename shows the server's occurrences, not the text's.
            let occurrences = match editor.rename_entries(cx) {
                Some(entries) => (entries, BoxKind::RenameEntry),
                None if embed.is_some() && !focused => (Vec::new(), BoxKind::Occurrence),
                None => (editor.occurrences(cx), BoxKind::Occurrence),
            };
            (
                editor.document.clone(),
                selections,
                cursor,
                editor.scroll_y,
                editor.scroll_x,
                occurrences,
                editor.search.clone(),
                editor.search_mark_rows(cx),
                editor.map.clone(),
                editor.caret_visible,
                editor.text_offset(),
                editor.hovered_row,
                editor.gutter_hovered,
            )
        });
        let run_rows: Vec<(usize, usize)> = self.editor.update(cx, |e, cx| e.run_rows(cx));
        // Vim mode's search highlight (`hlsearch`, incsearch, `:s///c`).
        let vim_boxes = self.editor.update(cx, |e, cx| e.vim_boxes(cx));
        // VS Code's selection highlight (`weep.editor.highlightStyle`).
        let selection_matches = self.editor.update(cx, |e, cx| e.selection_matches(cx));
        let block_selection = self.editor.read(cx).vim_block(cx);
        // VS Code draws no current-line wash while any selection is not
        // empty, a vim visual selection included.
        if options.vscode_highlight && selections.iter().any(|(s, _)| !s.is_empty()) {
            options.active_line = false;
        }
        // M10: a snippet session's tabstops.
        let snippet_boxes = self.editor.update(cx, |e, cx| e.snippet_boxes(cx));
        // M10: the marker lines' chips stand where a line-end note would.
        let chip_rows: Vec<usize> = self.editor.update(cx, |e, cx| {
            e.marker_blocks(cx)
                .iter()
                .flat_map(|b| [b.start, b.end])
                .collect()
        });
        // M10: the name being renamed, framed, and the pill after its line.
        let rename_name = self
            .editor
            .update(cx, |e, cx| e.rename_boxes(cx).map(|(name, _)| name));
        let rename_pill = self.editor.read(cx).rename_pill(&tm, window, cx);
        // M9: a coverage run this document has not looked at yet: the
        // store's generation and this file's lines in it.
        let new_coverage = options
            .coverage
            .then(|| annotate::new_coverage(&document, cx))
            .flatten();
        let mut gutter_marks: Vec<(usize, crate::annotations::GutterMark)> = Vec::new();
        let (breakpoints, execution) = self
            .editor
            .read(cx)
            .debug_marks(options.show_breakpoints, cx);
        // M12: the file's bookmarked rows, sorted.
        let bookmark_marks = self.editor.read(cx).bookmark_marks(cx);
        let lens_hovered = self.editor.read(cx).lens_hovered;
        let mut lenses: Vec<LensLayout> = Vec::new();
        let mut lens_boxes: Vec<(usize, usize, Range<Pixels>)> = Vec::new();
        let mut hinted_rows: Vec<inlay::HintedRow> = Vec::new();
        let map = folds;
        let mut rows = Vec::new();
        let mut mark_rows = Vec::new();
        let mut problem_mark_rows = Vec::new();
        let mut sticky = Vec::new();
        let total_rows = map.total;
        // The blame column (`editor/blame.rs`), its words laid out above.
        let blame_lines = self.editor.read(cx).blame.clone();
        let blame_hunks = blame_lines
            .as_ref()
            .map(|_| document.read(cx).hunks.clone())
            .unwrap_or_default();
        let number_font = editor_font(FontWeight(options.font_weight), false, &theme, &options);
        let shape_number = |text: String, color: Hsla, window: &mut Window| {
            let text = SharedString::from(text);
            window.text_system().shape_line(
                text.clone(),
                px(tm.font_size),
                &[TextRun {
                    len: text.len(),
                    font: number_font.clone(),
                    color,
                    background_color: None,
                    underline: None,
                    strikethrough: None,
                }],
                None,
            )
        };
        // Code vision titles: UI text (`editor.interline.text.*`), or the
        // grid's cells in the tui skin.
        let shape_lens = |text: &str, color: Hsla, window: &mut Window| match tm.cell {
            Some(_) => shape_glyph(text, color, &theme, tm.code_vision_font, &options, window),
            None => {
                let text = SharedString::from(text.to_string());
                window.text_system().shape_line(
                    text.clone(),
                    px(tm.code_vision_font),
                    &[TextRun {
                        len: text.len(),
                        font: theme.ui_font.clone(),
                        color,
                        background_color: None,
                        underline: None,
                        strikethrough: None,
                    }],
                    None,
                )
            }
        };
        let space_glyph = (options.whitespace || options.whitespace_in_selection).then(|| {
            shape_glyph(
                "·",
                theme.whitespace_indicator,
                &theme,
                tm.font_size,
                &options,
                window,
            )
        });
        let tab_glyph = (options.whitespace || options.whitespace_in_selection).then(|| {
            shape_glyph(
                "→",
                theme.whitespace_indicator,
                &theme,
                tm.font_size,
                &options,
                window,
            )
        });
        // The "ide" corner's highlighting level of the file (`editor/corner.rs`).
        let level = corner::level(cx, document.entity_id());
        // The IDEs' form of the proofreader's lines goes with their corner.
        let ide_proof = corner::is_ide(cx);
        document.update(cx, |doc, cx| {
            // A parse of a changed (or new) text starts off the main thread.
            doc.schedule_parse(cx);
            let line_count = doc.buffer.line_count();
            let visible = map.visible_rows(scroll_y, bounds, viewport);
            let first_display = visible.start;
            let last_display = visible.end;
            let (first_row, _) = map.at(first_display);
            let doc_folds: Vec<Fold> = doc.folds().to_vec();
            // Spans are sorted by start; walk them once for the visible window.
            let first_byte = doc.buffer.line_to_byte(first_row.min(line_count - 1));
            // Only the rows in view are highlighted: their runs of bytes,
            // a folded block's hidden rows left out.
            let shown_bytes = shown_byte_runs(&map, &doc.buffer, first_display..last_display);
            let spans = doc.spans_in(&shown_bytes).to_vec();
            let mut span_ix = spans.partition_point(|s| s.range.end <= first_byte);
            // The boxes: occurrences, the bracket pair and the find matches, as
            // char ranges in the whole buffer.
            let caret = doc.buffer.point_to_offset(cursor);
            // The chars of the rows in view, for the boxes worth placing.
            let shown_chars = match (shown_bytes.first(), shown_bytes.last()) {
                (Some(first), Some(last)) => {
                    doc.buffer.byte_to_char(first.start)..doc.buffer.byte_to_char(last.end)
                }
                _ => 0..0,
            };
            let (occurrences, occurrence_kind) = &occurrences;
            // A Markdown code span's wash, under every other box: its
            // pieces (the backticks, the code) as one box.
            let mut boxes: Vec<(Range<usize>, BoxKind)> = Vec::new();
            for span in &spans {
                if !span
                    .attribute
                    .split('+')
                    .any(|key| key == weep_syntax::MARKDOWN_CODE_SPAN)
                {
                    continue;
                }
                let range = doc.buffer.byte_to_char(span.range.start)
                    ..doc.buffer.byte_to_char(span.range.end);
                match boxes.last_mut() {
                    Some((last, _)) if last.end == range.start => last.end = range.end,
                    _ => boxes.push((range, BoxKind::CodeSpan)),
                }
            }
            // A tag's name, underlined (`weep.editor.underlineTags`).
            if options.underline_tags {
                for span in spans.iter().filter(|s| is_tag_key(s.attribute)) {
                    let range = doc.buffer.byte_to_char(span.range.start)
                        ..doc.buffer.byte_to_char(span.range.end);
                    boxes.push((range, BoxKind::Tag));
                }
            }
            // In Goto the word under the caret lies over the single search hit.
            if goto_preview {
                if let Some(matches) = search.take() {
                    boxes.extend(matches.iter().map(|m| (m.clone(), BoxKind::SearchMatch)));
                }
            }
            boxes.extend(
                occurrences
                    .iter()
                    .filter(|r| r.end >= shown_chars.start && r.start <= shown_chars.end)
                    .map(|r| (r.clone(), *occurrence_kind)),
            );
            boxes.extend(
                snippet_boxes
                    .iter()
                    .map(|(r, current)| (r.clone(), BoxKind::Snippet(*current))),
            );
            boxes.extend(rename_name.clone().map(|r| (r, BoxKind::Rename)));
            if selections.len() == 1 && selections[0].0.is_empty() {
                let byte = doc.buffer.char_to_byte(caret);
                let pair = doc
                    .edited_tree()
                    .and_then(|t| t.matching_bracket(byte))
                    .map(|(o, c)| (doc.buffer.byte_to_char(o), doc.buffer.byte_to_char(c)))
                    .or_else(|| analysis::matching_bracket(&doc.buffer, caret));
                if let Some((open, close)) = pair {
                    boxes.push((open..open + 1, BoxKind::Bracket));
                    boxes.push((close..close + 1, BoxKind::Bracket));
                } else if let Some((open, close)) = {
                    // A rope's clone shares its text.
                    let rope = doc.buffer.rope().clone();
                    // Quotes are ASCII: a byte that is not is no quote.
                    let char_at = |b: usize| rope.get_byte(b).filter(u8::is_ascii).map(char::from);
                    doc.edited_tree()
                        .and_then(|t| t.matching_quotes(byte, &char_at))
                } {
                    // The caret beside a string's quote: its two quotes,
                    // as the IDEs box them.
                    let (open, close) = (
                        doc.buffer.byte_to_char(open),
                        doc.buffer.byte_to_char(close),
                    );
                    boxes.push((open..open + 1, BoxKind::Bracket));
                    boxes.push((close..close + 1, BoxKind::Bracket));
                } else if let Some((open, close)) =
                    doc.edited_tree().and_then(|t| t.matching_tags(byte))
                {
                    // The caret in a tag: its element's two tags, the
                    // opening one up to its name (as the IDEs box them).
                    let chars = |r: Range<usize>| {
                        doc.buffer.byte_to_char(r.start)..doc.buffer.byte_to_char(r.end)
                    };
                    boxes.push((chars(open), BoxKind::Bracket));
                    boxes.push((chars(close), BoxKind::Bracket));
                }
            }
            // Only the matches in view are boxed; the marks are kept.
            let in_view = |ranges: &[Range<usize>]| {
                let first = ranges.partition_point(|r| r.end < shown_chars.start);
                let last = ranges.partition_point(|r| r.start <= shown_chars.end);
                first..last.max(first)
            };
            if let Some(search) = &search {
                for m in &search[in_view(search)] {
                    boxes.push((m.clone(), BoxKind::SearchMatch));
                }
            }
            boxes.extend(vim_boxes.iter().map(|m| (m.clone(), BoxKind::SearchMatch)));
            boxes.extend(
                selection_matches[in_view(&selection_matches)]
                    .iter()
                    .map(|m| (m.clone(), BoxKind::SelectionMatch)),
            );
            mark_rows.extend(search_marks.iter().copied());
            // The web pack: the colours a server found in the text, each
            // underlined in itself (before the problems, whose underline
            // lies over a colour's on the same text).
            for swatch in doc.colour_swatches() {
                if swatch.range.start <= shown_chars.end && shown_chars.start <= swatch.range.end {
                    boxes.push((swatch.range, BoxKind::Colour(swatch.rgba)));
                }
            }
            // The problems (M6, M7): a 2 px underline under each, one cell
            // wide when the parser's missing token has no width, and a mark
            // on the scrollbar; the server's diagnostics once it published,
            // else the parser's errors while `editor.markupWithoutSmartMode`.
            let problems = corner::by_level(doc.problems(options.markup).to_vec(), level);
            // M9 (`editor/annotate.rs`): the notes after each row's end, the
            // related spans' underlines, the gutter marks, the coverage.
            let len_chars = doc.buffer.len_chars();
            let notes = if options.inline_problems {
                let row_of = |offset: usize| doc.buffer.offset_to_point(offset.min(len_chars)).row;
                let labels = doc.span_labels();
                for label in labels.iter().filter(|l| !l.range.is_empty()) {
                    boxes.push((label.range.clone(), BoxKind::Related(label.severity)));
                }
                let rows = |items: Vec<(usize, Severity, &str)>| -> Vec<(usize, Severity, String)> {
                    items
                        .into_iter()
                        .map(|(o, s, t)| (row_of(o), s, t.to_string()))
                        .collect()
                };
                annotate::row_notes(
                    &rows(
                        // A proofreader's remarks stay off the line ends
                        // (prose has one on most lines; the IDEs say theirs
                        // on hover alone): the underline, the hover card
                        // and the Problems tool say them.
                        problems
                            .iter()
                            .filter(|p| matches!(corner::kind_of(p), corner::Kind::Problem(_)))
                            .map(|p| (p.range.start, p.severity, p.message.as_str()))
                            .collect(),
                    ),
                    &rows(
                        labels
                            .iter()
                            .map(|l| (l.range.start, l.severity, l.text.as_str()))
                            .collect(),
                    ),
                )
            } else {
                Default::default()
            };
            let mut notes = notes;
            for row in &chip_rows {
                notes.remove(row);
            }
            if options.gutter_marks {
                let placed: Vec<(usize, crate::annotations::GutterMark)> = doc
                    .gutter_marks()
                    .into_iter()
                    .map(|m| (doc.buffer.offset_to_point(m.offset.min(len_chars)).row, m))
                    .filter(|(row, _)| {
                        !(options.run_in_gutter && run_rows.iter().any(|(r, _)| r == row))
                    })
                    .collect();
                gutter_marks = annotate::row_marks(placed);
            }
            if let Some((generation, file)) = &new_coverage {
                doc.set_coverage(*generation, file.as_ref());
            }
            let coverage = if options.coverage {
                doc.coverage_rows().to_vec()
            } else {
                Vec::new()
            };
            for p in problems {
                let range = if p.range.is_empty() {
                    p.range.start..p.range.start + 1
                } else {
                    p.range.clone()
                };
                // The IDEs' form: the proofreader's kinds in their own
                // lines, a long sentence under its last word alone.
                let proof = match corner::kind_of(&p) {
                    _ if !ide_proof => None,
                    corner::Kind::Grammar => Some(Proof::Grammar),
                    corner::Kind::Typo => Some(Proof::Typo),
                    corner::Kind::Style => Some(Proof::Style),
                    corner::Kind::Problem(_) => None,
                };
                match proof {
                    Some(proof) => {
                        let range = if corner::is_long_sentence(&p)
                            && range.end <= doc.buffer.len_chars()
                        {
                            let word = corner::last_word(&doc.buffer.slice(range.clone()));
                            range.start + word.start..range.start + word.end
                        } else {
                            range
                        };
                        boxes.push((range, BoxKind::Proof(proof)));
                    }
                    None => boxes.push((range, BoxKind::Problem(p.severity))),
                }
                // The bar carries the problems; the proofreader's grammar,
                // typos and style only with `weep.editor.proofreadingMarks`.
                if options.proof_marks || matches!(corner::kind_of(&p), corner::Kind::Problem(_)) {
                    let pt = doc.buffer.offset_to_point(p.range.start);
                    problem_mark_rows.push((map.display_row(pt.row, pt.column), p.severity));
                }
            }
            // Fleet's spellchecker: each typo's underline and its row's mark in
            // `problem.info`. A word that ends at the caret is being typed:
            // it waits for a space or a move.
            let typing = Some(caret);
            let typos = match level.typos() {
                true => doc.misspellings(cx).to_vec(),
                false => Vec::new(),
            };
            for typo in typos {
                if typing == Some(typo.end) {
                    continue;
                }
                if options.proof_marks {
                    let pt = doc.buffer.offset_to_point(typo.start);
                    problem_mark_rows.push((map.display_row(pt.row, pt.column), Severity::Info));
                }
                if typo.start <= shown_chars.end && shown_chars.start <= typo.end {
                    boxes.push((
                        typo,
                        if ide_proof {
                            BoxKind::Proof(Proof::Typo)
                        } else {
                            BoxKind::Typo
                        },
                    ));
                }
            }
            // The worst severity of a row marks it.
            problem_mark_rows.sort_unstable();
            problem_mark_rows.dedup_by_key(|(row, _)| *row);
            let current_block = analysis::current_block(&doc.buffer, cursor.row);
            let tab_width = doc.buffer.indent.width;
            // Each guide level's block on the last row laid: its first
            // display row and whether its guide is dashed.
            let mut guide_blocks: Vec<(usize, bool)> = Vec::new();
            let mut guide_row: Option<usize> = None;
            let mut shaped_rows: Vec<(usize, LineSpans)> = Vec::new();
            let mut d = first_display;
            let mut row_cache: Option<(usize, String)> = None;
            while d < last_display {
                if map.is_gap(d) {
                    // An interline block's rows: its view lies over them.
                    d += 1;
                    continue;
                }
                let (row, seg) = map.at(d);
                let source = match &row_cache {
                    Some((r, s)) if *r == row => s.clone(),
                    _ => {
                        let s = doc.buffer.line(row);
                        row_cache = Some((row, s.clone()));
                        s
                    }
                };
                let line_start = doc.buffer.line_to_byte(row);
                let line_end = line_start + source.len();
                let line_spans: Vec<(Range<usize>, &'static str)> = match shaped_rows.last() {
                    Some((r, s)) if *r == row => s.clone(),
                    _ => {
                        let mut line_spans = Vec::new();
                        let mut i = span_ix;
                        while i < spans.len() && spans[i].range.start < line_end {
                            let s = &spans[i];
                            if s.range.end > line_start {
                                let a = s.range.start.max(line_start) - line_start;
                                let b = s.range.end.min(line_end) - line_start;
                                if b > a {
                                    line_spans.push((a..b, s.attribute));
                                }
                            }
                            if s.range.end <= line_end {
                                span_ix = i + 1;
                            }
                            i += 1;
                        }
                        shaped_rows.push((row, line_spans.clone()));
                        line_spans
                    }
                };
                let cols = map.segment_range(&doc.buffer, row, seg);
                let fold = map.fold_at_head(row).cloned();
                let char_start = doc.buffer.line_to_char(row);
                // A folded head shows its text up to the fold, then the mark.
                let seg_cols = map.shown_cols(&doc.buffer, row, seg);
                let folded = fold.as_ref();
                let seg_source = &source
                    [byte_of_col(&source, seg_cols.start)..byte_of_col(&source, seg_cols.end)];
                let seg_byte_start = byte_of_col(&source, seg_cols.start);
                let seg_spans: Vec<(Range<usize>, &'static str)> = line_spans
                    .iter()
                    .filter(|(r, _)| {
                        r.start < seg_byte_start + seg_source.len() && r.end > seg_byte_start
                    })
                    .map(|(r, a)| {
                        (
                            r.start.max(seg_byte_start) - seg_byte_start
                                ..r.end.min(seg_byte_start + seg_source.len()) - seg_byte_start,
                            *a,
                        )
                    })
                    .collect();
                let line = map.display_line(&doc.buffer, row, &source, &seg_cols);
                let shaped =
                    shape_display_line(&line, &seg_spans, &theme, tm.font_size, &options, window);
                let folded_layout = folded.map(|f| {
                    // Fleet writes three periods across the mark's three cells
                    // (fifteenth pass), not an ellipsis glyph.
                    let mark = shape_glyph(
                        if tm.cell.is_some() { "⋯" } else { "..." },
                        theme.folded_mark_text,
                        &theme,
                        tm.font_size,
                        &options,
                        window,
                    );
                    let end_source = doc.buffer.line(f.end_row);
                    let end_line_start = doc.buffer.line_to_char(f.end_row);
                    let tail_col = f
                        .inner
                        .end
                        .saturating_sub(end_line_start)
                        .min(end_source.chars().count());
                    let tail_line = map.display_tail(&doc.buffer, f.end_row, &end_source, tail_col);
                    let tail =
                        shape_display_line(&tail_line, &[], &theme, tm.font_size, &options, window);
                    FoldedMarkLayout {
                        at: line.text.len(),
                        mark,
                        tail,
                    }
                });
                let run_index = if seg == 0 && options.run_in_gutter {
                    run_rows.iter().find(|(r, _)| *r == row).map(|(_, i)| *i)
                } else {
                    None
                };
                let mark = (seg == 0)
                    .then(|| gutter_marks.iter().find(|(r, _)| *r == row))
                    .flatten()
                    .map(|(_, m)| m.kind);
                let show_number = seg == 0
                    && options.line_numbers != LineNumbers::Off
                    && ((run_index.is_none() && mark.is_none())
                        || options.run_after_numbers
                        || tm.cell.is_some());
                // The notes go after the row's last glyph (the folded
                // block's tail on a folded head), cut at the view's right edge.
                let end_note = notes
                    .get(&row)
                    .filter(|_| !map.continues(row, seg))
                    .and_then(|row_notes| {
                        let end_x = shaped.width
                            + folded_layout.as_ref().map_or(px(0.), |f| {
                                space_width * tm.folded_mark_cells + f.tail.width
                            });
                        let indent = if seg > 0 {
                            tm.wrap_indent + f32::from(space_width) * map.wrap_indent(row) as f32
                        } else {
                            0.
                        };
                        let left = text_offset + px(tm.gutter_width + indent) + end_x - scroll_x;
                        let room = bounds.size.width - px(tm.scrollbar_thumb) - left;
                        let cols = (room / space_width).floor().max(0.) as usize;
                        let pieces = annotate::clip_notes(row_notes, cols);
                        if pieces.is_empty() {
                            return None;
                        }
                        let runs: Vec<TextRun> = pieces
                            .iter()
                            .map(|(text, severity)| TextRun {
                                len: text.len(),
                                font: number_font.clone(),
                                color: annotate::note_color(*severity, &theme),
                                background_color: None,
                                underline: None,
                                strikethrough: None,
                            })
                            .collect();
                        let text: String = pieces.into_iter().map(|(text, _)| text).collect();
                        let note = window.text_system().shape_line(
                            SharedString::from(text),
                            px(tm.font_size),
                            &runs,
                            None,
                        );
                        Some((end_x, note))
                    });
                let row_coverage = coverage
                    .binary_search_by_key(&row, |l| l.line)
                    .ok()
                    .map(|ix| coverage[ix].covered);
                let number = show_number.then(|| {
                    let color = if row == cursor.row && (embed.is_none() || focused) {
                        theme.line_number_current
                    } else {
                        theme.line_number
                    };
                    let text = crate::vim::effects::number_text(
                        options.line_numbers,
                        options.caret_number_zero,
                        row,
                        cursor.row,
                    );
                    shape_number(text, color, window)
                });
                let blame = blame_lines.as_ref().and_then(|lines| {
                    let line = lines.get(row)?;
                    let words = blame_column
                        .as_ref()
                        .and_then(|c| c.commits.get(&line.short_id))
                        .filter(|_| !line.uncommitted);
                    // An uncommitted row's bar is its line status's colour;
                    // a commit's fades with its age.
                    let color = match words {
                        Some(words) => blame::bar_color(
                            theme.git_blame_bg,
                            words.age,
                            crate::theme::metrics::BLAME_FADE_DAYS,
                            crate::theme::metrics::BLAME_FADE_FLOOR,
                        ),
                        None => blame::uncommitted_color(
                            blame_hunks
                                .iter()
                                .find(|h| h.rows > 0 && hunk_covers(h, row))
                                .map(|h| h.kind),
                            &theme,
                        ),
                    };
                    // A chunk is a run of rows from one commit; its first row
                    // carries the date and the author.
                    let head = seg == 0 && blame::chunk_head(lines, row);
                    let (date, author) = match words.filter(|_| head) {
                        Some(w) => (Some(w.date.clone()), Some(w.author.clone())),
                        None => (None, None),
                    };
                    Some(BlameLayout {
                        date,
                        author,
                        color,
                    })
                });
                let char_end = char_start + seg_cols.end;
                let seg_char_start = char_start + seg_cols.start;
                let last_seg = seg_cols.end == cols.end && fold.is_none();
                let row_boxes = boxes
                    .iter()
                    .filter(|(r, kind)| {
                        let at_end =
                            matches!(kind, BoxKind::Problem(_)) && last_seg && r.start == char_end;
                        // M10: an empty tabstop shows where it is, ends included.
                        let empty_stop = matches!(kind, BoxKind::Snippet(_) | BoxKind::Rename)
                            && r.is_empty()
                            && (seg_char_start..=char_end).contains(&r.start);
                        empty_stop || ((r.start < char_end || at_end) && r.end > seg_char_start)
                    })
                    .map(|(r, kind)| {
                        let a = r.start.clamp(seg_char_start, char_end) - seg_char_start;
                        let b = r.end.min(char_end) - seg_char_start;
                        (line.display_range(a, b), *kind)
                    })
                    .collect();
                let guides = if options.indent_guides && seg == 0 {
                    let indent = analysis::effective_indent(&doc.buffer, row);
                    let tab = tab_width.max(1);
                    let levels = indent.div_ceil(tab);
                    // The blocks of the row before carry on; a level new
                    // here starts its block here, unless this is the first
                    // row laid (or one after a fold), whose blocks are
                    // looked up.
                    let follows = guide_row.is_some_and(|r| r + 1 == row);
                    guide_blocks.truncate(if follows { levels } else { 0 });
                    for level in guide_blocks.len()..levels {
                        let col = level * tab;
                        let start = if follows {
                            row
                        } else {
                            analysis::block_start(&doc.buffer, row, col)
                        };
                        // The innermost fold opened on the head row.
                        let dashed = start.checked_sub(1).is_some_and(|head| {
                            doc_folds
                                .iter()
                                .rfind(|f| f.start_row == head)
                                .is_some_and(|f| f.dashed)
                        });
                        let top = map.display_row(start, 0);
                        guide_blocks.push((top, dashed));
                    }
                    guide_row = Some(row);
                    guide_blocks
                        .iter()
                        .enumerate()
                        .map(|(level, (top, dashed))| {
                            let col = level * tab;
                            let current = current_block
                                .as_ref()
                                .is_some_and(|(c, rows)| *c == col && rows.contains(&row));
                            IndentGuide {
                                col: line.drawn_column(col, true),
                                current,
                                dashed: dashed.then(|| d.saturating_sub(*top)),
                            }
                        })
                        .collect()
                } else {
                    Vec::new()
                };
                let chevron = if options.foldings && seg == 0 {
                    if fold.is_some() {
                        Some(true)
                    } else if gutter_hovered && doc_folds.iter().any(|f| f.start_row == row) {
                        Some(false)
                    } else {
                        None
                    }
                } else {
                    None
                };
                // Whitespace marks: everywhere with `editor.renderWhitespace`,
                // else inside the selected text (VS Code's "selection").
                let selected: Vec<Range<usize>> =
                    if !options.whitespace && options.whitespace_in_selection {
                        selections
                            .iter()
                            .filter_map(|(sel, _)| {
                                let (a, b) = (sel.anchor.min(sel.head), sel.anchor.max(sel.head));
                                (a < char_end && b > seg_char_start).then(|| {
                                    line.display_range(
                                        a.clamp(seg_char_start, char_end) - seg_char_start,
                                        b.min(char_end) - seg_char_start,
                                    )
                                })
                            })
                            .collect()
                    } else {
                        Vec::new()
                    };
                let shows = |b: usize| {
                    wrap_marks::whitespace_shown(
                        options.whitespace,
                        options.whitespace_in_selection,
                        &selected,
                        b,
                    )
                };
                let spaces = if options.whitespace || !selected.is_empty() {
                    line.text
                        .char_indices()
                        .filter(|(b, c)| *c == ' ' && !line.tabs.iter().any(|t| t.contains(b)))
                        .filter(|(b, _)| line.hint_at(*b).is_none() && shows(*b))
                        .map(|(b, _)| b)
                        .collect()
                } else {
                    Vec::new()
                };
                let tab_marks: Vec<usize> = line
                    .tabs
                    .iter()
                    .map(|t| t.start)
                    .filter(|b| shows(*b))
                    .collect();
                if seg == 0 && !line.hints.is_empty() {
                    hinted_rows.push(inlay::HintedRow {
                        row,
                        line: line.clone(),
                        shaped: shaped.clone(),
                    });
                }
                rows.push(LaidOutRow {
                    display: d,
                    row,
                    cols: seg_cols,
                    line,
                    shaped,
                    number,
                    boxes: row_boxes,
                    guides,
                    chevron,
                    run_icon: run_index.is_some(),
                    mark,
                    bookmark: seg == 0
                        && bookmark_marks.binary_search_by_key(&row, |m| m.0).is_ok(),
                    mnemonic: bookmark_marks
                        .binary_search_by_key(&row, |m| m.0)
                        .ok()
                        .filter(|_| seg == 0)
                        .and_then(|ix| bookmark_marks[ix].1),
                    end_note,
                    coverage: row_coverage,
                    folded: folded_layout,
                    spaces,
                    tab_marks,
                    continuation: seg > 0,
                    wrap_x: if seg > 0 {
                        tm.wrap_indent + f32::from(space_width) * map.wrap_indent(row) as f32
                    } else {
                        0.
                    },
                    continues: map.continues(row, seg),
                    wrap_marks: wrap_marks::row_marks(
                        options.wrap_marks,
                        seg > 0,
                        map.continues(row, seg),
                        options.wrap_marks == wrap_marks::WrapMarks::CaretLine
                            // The caret's line alone, as the IDEs: a selection's
                            // other lines show none.
                            && selections.iter().any(|(_, head)| head.row == row),
                    ),
                    blame,
                });
                d += 1;
            }
            // Code vision rows in view: each lens's title from the line's
            // first non-blank column, `editor.interline.text.default` and
            // `.hovered` under the pointer.
            if !map.lens_rows.is_empty() {
                let vision = doc.code_vision();
                let in_view = map
                    .lens_rows
                    .iter()
                    .copied()
                    .filter(|d| (first_display..last_display).contains(d));
                for d in in_view {
                    let Some(row) = map.lens_at(d) else { continue };
                    let Some((_, row_lenses)) = vision.iter().find(|(r, _)| *r == row) else {
                        continue;
                    };
                    let mut indent = 0;
                    for c in doc.buffer.line(row).chars() {
                        match c {
                            ' ' => indent += 1,
                            '\t' => indent += tab_width - indent % tab_width.max(1),
                            _ => break,
                        }
                    }
                    let mut column = indent as f32;
                    if !map.hints.row(row).is_empty() {
                        let source = doc.buffer.line(row);
                        let cols = map.shown_cols(&doc.buffer, row, 0);
                        let line = map.display_line(&doc.buffer, row, &source, &cols);
                        column = line.drawn_column(indent, false);
                    }
                    let mut x = space_width * column;
                    let mut entries = Vec::new();
                    for (ix, lens) in row_lenses.iter().enumerate() {
                        let color = if lens_hovered == Some((row, ix)) {
                            theme.interline_text_hovered
                        } else {
                            theme.interline_text
                        };
                        let shaped = shape_lens(&lens.title, color, window);
                        let width = shaped.width;
                        lens_boxes.push((row, ix, x..x + width));
                        entries.push((x, shaped));
                        x += width + px(tm.code_vision_gap);
                    }
                    lenses.push(LensLayout {
                        display: d,
                        entries,
                    });
                }
            }
            // Sticky lines: the heads of the blocks enclosing the first visible row.
            if options.sticky_lines && first_display > 0 {
                let (head_row, limit) = if goto_preview {
                    // A pinned header replaces the first row. Keep it only
                    // while its block still contains the row below.
                    let target = map.top(map.display_row(cursor.row, cursor.column)) - scroll_y;
                    (
                        map.at(first_display + 1).0,
                        preview_headers(target, lh, options.sticky_max),
                    )
                } else {
                    (first_row, options.sticky_max)
                };
                let heads = enclosing_heads(&doc_folds, head_row);
                let heads: Vec<usize> = heads
                    .into_iter()
                    .filter(|h| *h < first_row && !map.is_hidden(*h))
                    // A YAML document's `---` folds and is no head (Fleet's).
                    .filter(|h| {
                        doc.language != Some(Language::Yaml)
                            || !weep_syntax::yaml::is_document_start(&doc.buffer.line(*h))
                    })
                    .take(limit)
                    .collect();
                for head in heads {
                    let source = doc.buffer.line(head);
                    let cols = 0..doc.buffer.line_len(head);
                    let line = map.display_line(&doc.buffer, head, &source, &cols);
                    let line_start = doc.buffer.line_to_byte(head);
                    let line_end = line_start + source.len();
                    // A head is above the rows in view: its own spans.
                    let head_spans: Vec<(Range<usize>, &'static str)> = doc
                        .spans_of(line_start..line_end)
                        .iter()
                        .filter(|s| s.range.start < line_end && s.range.end > line_start)
                        .map(|s| {
                            (
                                s.range.start.max(line_start) - line_start
                                    ..s.range.end.min(line_end) - line_start,
                                s.attribute,
                            )
                        })
                        .collect();
                    let shaped = shape_display_line(
                        &line,
                        &head_spans,
                        &theme,
                        tm.font_size,
                        &options,
                        window,
                    );
                    let number = (options.line_numbers != LineNumbers::Off)
                        .then(|| shape_number((head + 1).to_string(), theme.line_number, window));
                    sticky.push(StickyLayout {
                        row: head,
                        shaped,
                        number,
                    });
                }
            }
        });
        let caret_mark_rows: Vec<usize> = selections
            .iter()
            .map(|(_, p)| map.display_row(p.row, p.column))
            .collect();
        // Vim's rows past the end, each starting with `~` (`editor/vim.rs`).
        let (overscroll, end_marks) = {
            let e = self.editor.read(cx);
            (e.overscroll(cx), e.vim_tildes(cx))
        };
        let end_mark = end_marks.then(|| {
            let mark = crate::vim::effects::END_OF_BUFFER.to_string();
            shape_number(mark, theme.line_number, window)
        });
        self.editor.update(cx, |editor, _| {
            editor.sticky_rows = sticky.iter().map(|s| s.row).collect();
            editor.lens_boxes = lens_boxes;
            editor.hinted_rows = hinted_rows;
            editor.gutter_marks = gutter_marks;
            if tm.cell.is_some() {
                // What the tui frame's right edge paints: the bar in rows and
                // the marks Fleet's scrollbar carries.
                let mut marks = Vec::new();
                if options.scrollbar_marks {
                    marks.extend(mark_rows.iter().map(|r| (*r, theme.search_result_mark)));
                    marks.extend(
                        caret_mark_rows
                            .iter()
                            .map(|r| (*r, theme.current_line_mark)),
                    );
                    marks.extend(problem_mark_rows.iter().map(|(r, severity)| {
                        let color = match severity {
                            Severity::Error => theme.problem_error_mark,
                            Severity::Warning => theme.problem_warning_mark,
                            Severity::Weak => theme.problem_weak_mark,
                            Severity::Info => theme.problem_info_underline,
                        };
                        (*r, color)
                    }));
                }
                editor.tui_bar = TuiBar {
                    offset: scroll_y / lh,
                    visible: bounds.size.height / lh,
                    total: total_rows as f32 + overscroll / lh,
                    rows: total_rows,
                    marks,
                };
            }
        });
        Prepaint {
            hitbox,
            rows,
            scroll_y,
            scroll_x,
            selections,
            block_selection,
            cursor,
            focused,
            line_wash,
            caret_visible,
            total_rows,
            overscroll,
            end_mark,
            tm,
            options,
            space_width,
            mark_rows,
            caret_mark_rows,
            problem_mark_rows,
            text_offset,
            sticky,
            space_glyph,
            tab_glyph,
            hovered_row: hovered,
            gutter_hovered,
            map,
            lenses,
            breakpoints,
            execution,
            rename_pill,
        }
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        let theme = cx.global::<Theme>().clone();
        let tm = prepaint.tm;
        let goto_preview = self.editor.read(cx).goto_preview && tm.cell.is_none();
        let options = prepaint.options.clone();
        let lh = px(tm.line_height);
        let focus_handle = self.editor.read(cx).focus_handle.clone();
        window.handle_input(
            &focus_handle,
            ElementInputHandler::new(bounds, self.editor.clone()),
            cx,
        );
        let pointer = if self.editor.read(cx).carries_text() {
            // Carried text: a hand, with the copy's plus while Ctrl (Option
            // on macOS) is held; the look follows the key without a move.
            let editor = self.editor.entity_id();
            window.on_modifiers_changed(move |_, _, cx| cx.notify(editor));
            if text_drag::copies(&window.modifiers()) {
                CursorStyle::DragCopy
            } else {
                CursorStyle::ClosedHand
            }
        } else if self.editor.read(cx).chevron_hovered {
            CursorStyle::PointingHand
        } else {
            CursorStyle::IBeam
        };
        window.set_cursor_style(pointer, &prepaint.hitbox);

        let origin_x = bounds.origin.x + prepaint.text_offset;
        let text_x = origin_x + px(tm.gutter_width) - prepaint.scroll_x;
        let number_right = origin_x + px(tm.gutter_number_right);
        let right = bounds.origin.x + bounds.size.width;
        // The current line's wash starts past the blame column's bar while
        // the column is shown (M10 git pass), at the island's edge else.
        let wash_left = |laid: &LaidOutRow| {
            if laid.blame.is_some() && tm.cell.is_none() {
                origin_x
                    + px(tm.blame_bar_x + tm.blame_bar_width + tm.blame_wash_gap
                        - tm.current_line_left)
            } else {
                bounds.origin.x
            }
        };
        let buffer_rows: Vec<(usize, usize)> = {
            let document = self.editor.read(cx).document.read(cx);
            prepaint
                .rows
                .iter()
                .map(|r| {
                    let start = document.buffer.line_to_char(r.row);
                    (start + r.cols.start, start + r.cols.end)
                })
                .collect()
        };
        let caret_rows: Vec<usize> = prepaint.selections.iter().map(|(_, p)| p.row).collect();
        // The selections as Fleet draws them: one shape over their rows, each
        // row painting its piece (`editor/selection_shape.rs`).
        let selection_pieces = if tm.cell.is_none() {
            selection_pieces(prepaint, &buffer_rows, text_x, &tm)
        } else {
            Vec::new()
        };
        // `editor.caretSmoothAnimation`: one caret glides to its new place (the
        // block caret, which Fleet moves at once, does not).
        let glide_offset = {
            let target = (options.smooth_caret
                && tm.cell.is_none()
                && options.caret_shape != CaretShape::Block
                && prepaint.selections.len() == 1)
                .then(|| {
                    let (_, p) = &prepaint.selections[0];
                    prepaint.rows.iter().find_map(|laid| {
                        let on_row = p.row == laid.row
                            && (laid.cols.contains(&p.column)
                                || (p.column == laid.cols.end
                                    && !next_segment_owns(prepaint, laid, p.column)));
                        on_row.then(|| {
                            let x = laid.shaped.x_for_index(
                                laid.line.display_byte_for_char(p.column - laid.cols.start),
                            );
                            let indent = laid.wrap_x;
                            (
                                f32::from(x) + indent,
                                f32::from(prepaint.map.top(laid.display)),
                            )
                        })
                    })
                })
                .flatten();
            let now = std::time::Instant::now();
            let shown = self.editor.update(cx, |e, _| match target {
                Some(target) => {
                    let glide = e.caret_glide.take();
                    let (glide, shown) = glide_step(glide, target, now);
                    e.caret_glide = glide;
                    shown
                }
                None => {
                    e.caret_glide = None;
                    (0., 0.)
                }
            });
            match target {
                Some(target) if shown != target => {
                    window.request_animation_frame();
                    point(px(shown.0 - target.0), px(shown.1 - target.1))
                }
                _ => point(px(0.), px(0.)),
            }
        };
        let device_px = px(1. / window.scale_factor());
        let sticky_count = prepaint.sticky.len();
        // M10: an unmerged file's marker blocks (`editor/markers.rs`).
        let (marker_rows, marker_block_rows) = self.editor.update(cx, |e, cx| {
            let blocks = e.marker_blocks(cx);
            (markers::washed_rows(&blocks), markers::block_rows(&blocks))
        });
        window.with_content_mask(Some(ContentMask { bounds }), |window| {
            if let Some(cell) = tm.cell {
                paint_tui(
                    &self.editor,
                    cell,
                    bounds,
                    prepaint,
                    &buffer_rows,
                    window,
                    cx,
                );
                return;
            }
            // What belongs to the text is clipped at the gutter's right edge,
            // so a line scrolled sideways passes under the gutter; the
            // gutter's own marks and the row washes are not.
            let text_left = origin_x + px(tm.gutter_width);
            let text_mask = ContentMask {
                bounds: Bounds::from_corners(
                    point(text_left, bounds.origin.y),
                    bounds.bottom_right(),
                ),
            };
            // `editor.guides`: the rulers, behind everything.
            if options.show_guides {
                window.with_content_mask(Some(text_mask), |window| {
                    // 1 px on whole device pixels, centred on the column's edge, in
                    // `editor.indentGuide` at half strength (M10 editor forms, `wrap`:
                    // Fleet's 1061.5-1062.5, `#262729`, the key's white at 0x21 halved).
                    let width = crate::theme::device_line(window, 1.);
                    for col in &options.guides {
                        let x = text_x + prepaint.space_width * *col as f32 - width / 2.;
                        window.paint_quad(fill(
                            Bounds::new(point(x, bounds.origin.y), size(width, bounds.size.height)),
                            theme.indent_guide.opacity(0.5),
                        ));
                    }
                });
            }
            let (hunks, status_popup, status_hovered) = {
                let e = self.editor.read(cx);
                (
                    e.document.read(cx).hunks.clone(),
                    e.status_popup,
                    e.status_hovered,
                )
            };
            let end_x = origin_x + px(tm.gutter_number_left);
            paint_end_marks(prepaint, bounds, end_x, lh, window, cx);
            for (ix, laid) in prepaint.rows.iter().enumerate() {
                let y = bounds.origin.y + prepaint.map.top(laid.display) - prepaint.scroll_y;
                let row_text_x = text_x + px(laid.wrap_x);
                // M10: a marker block's rows, washed `diff.conflict` past
                // the bar in `editor.gitDiff.background.conflict` that
                // stands where the line status does (merge-20).
                if marker_rows.binary_search(&laid.row).is_ok() {
                    let bar_x = bounds.origin.x + px(tm.line_status_x);
                    let bar_w = px(tm.line_status_width);
                    window.paint_quad(fill(
                        Bounds::from_corners(point(bar_x + bar_w, y), point(right, y + lh)),
                        theme.diff_conflict_bg,
                    ));
                    window.paint_quad(fill(
                        Bounds::new(point(bar_x, y), size(bar_w, lh)),
                        theme.git_conflict_bg,
                    ));
                }
                // The current line's wash, across gutter and text alike, under
                // everything else on the row (it stays under a selection).
                // With `weep.editor.currentLineHighlight` `row` (the JetBrains
                // IDEs'), only the display row a caret is on; another view's
                // wash (`line_wash`) stays the whole line's.
                let row_only = options.active_row && prepaint.line_wash.is_none();
                if (options.active_line || prepaint.line_wash.is_some())
                    && caret_rows.contains(&laid.row)
                    && (!row_only || caret_on_display_row(prepaint, laid))
                {
                    let color = if let Some(wash) = prepaint.line_wash {
                        wash
                    // M10: Fleet washes the line of a rename as unfocused
                    // (`#28292B`, `rename-open-81.png`).
                    } else if prepaint.focused && prepaint.rename_pill.is_none() {
                        theme.current_line_focused
                    } else {
                        theme.current_line
                    };
                    let (mut wash, mut corners) =
                        line_wash(wash_left(laid), bounds.right(), y, lh, &tm);
                    // Soft-wrapped, Fleet washes the line as one box over its display
                    // rows, clear of the scrollbar and rounded at both ends (M10 pass,
                    // `wrap`: 382-1266 x 98-164 for a line of three rows).
                    if goto_preview || options.soft_wrap {
                        wash.size.width = (wash.size.width - px(tm.scrollbar_thumb)).max(px(0.));
                    }
                    if options.soft_wrap && !row_only {
                        let continued = prepaint
                            .rows
                            .get(ix + 1)
                            .is_some_and(|next| next.row == laid.row && next.continuation);
                        let r = px(tm.current_line_radius);
                        corners = Corners {
                            top_left: if laid.continuation { px(0.) } else { r },
                            top_right: if laid.continuation { px(0.) } else { r },
                            bottom_right: if continued { px(0.) } else { r },
                            bottom_left: if continued { px(0.) } else { r },
                        };
                    } else if goto_preview {
                        corners = Corners::all(px(tm.current_line_radius));
                    }
                    window.paint_quad(fill(wash, color).corner_radii(corners));
                }
                // M8: the execution point's line, over the current line's wash
                // and in its shape (batch 13: Fleet's row is `debug.currentFrame`
                // over the current line when the caret is on it).
                if let Some(top) = prepaint.execution_on(laid) {
                    let (wash, corners) = line_wash(wash_left(laid), bounds.right(), y, lh, &tm);
                    window
                        .paint_quad(fill(wash, execution_wash(&theme, top)).corner_radii(corners));
                }
                // The git line status (ninth pass): a bar on the island's edge for
                // each changed run, wider under the pointer and with its popup
                // open; the open hunk's rows wash across the text.
                for (ix, hunk) in hunks.iter().enumerate() {
                    // A marker block's rows show its own bar instead (merge-20).
                    if !hunk_covers(hunk, laid.row)
                        || marker_block_rows.binary_search(&laid.row).is_ok()
                    {
                        continue;
                    }
                    if status_popup == Some(ix) {
                        let left =
                            bounds.origin.x + px(tm.line_status_x + tm.line_status_active_width);
                        window.paint_quad(fill(
                            Bounds::new(point(left, y), size(right - left, lh)),
                            theme.git_hunk_wash,
                        ));
                    }
                    // With the blame column shown the line status is its
                    // bar's colour on uncommitted rows (M10 git pass).
                    if laid.blame.is_some() {
                        continue;
                    }
                    let width = if status_popup == Some(ix) {
                        tm.line_status_active_width
                    } else if status_hovered == Some(ix) {
                        tm.line_status_hover_width
                    } else {
                        tm.line_status_width
                    };
                    let color = match hunk.kind {
                        weep_git::HunkKind::Added => theme.git_added_bg,
                        weep_git::HunkKind::Modified => theme.git_modified_bg,
                        weep_git::HunkKind::Deleted => theme.git_deleted_bg,
                    };
                    // A deletion has no rows: a short mark on the boundary (estimate).
                    let (top, height) = if hunk.rows == 0 {
                        (y - px(1.33), px(2.67))
                    } else {
                        (y, lh)
                    };
                    window.paint_quad(fill(
                        Bounds::new(
                            point(bounds.origin.x + px(tm.line_status_x), top),
                            size(px(width), height),
                        ),
                        color,
                    ));
                }
                // M9: the coverage stripe at the gutter's right edge.
                if let Some(covered) = laid.coverage {
                    window.paint_quad(fill(
                        Bounds::new(
                            point(origin_x + px(tm.coverage_x), y),
                            size(px(tm.coverage_width), lh),
                        ),
                        annotate::coverage_color(covered, &theme),
                    ));
                }
                window.with_content_mask(Some(text_mask), |window| {
                    // Occurrences, the bracket pair and the find matches.
                    for (range, kind) in &laid.boxes {
                        let x0 = laid.shaped.x_for_index(range.start);
                        let x1 = laid.shaped.x_for_index(range.end);
                        // The lines under the text are drawn over the
                        // selections, below.
                        if kind.is_underline() {
                            continue;
                        }
                        // M10: a tabstop's frame as Fleet draws it (the
                        // forms probe, `snippets-rust-test-expanded.png`): a
                        // 1 px line with square corners, the line's full
                        // height, from 1 px left of the first glyph to the
                        // end of the last; an empty tabstop or `$0` one cell
                        // wide. `snippet.selected` for the active one,
                        // `snippet` for the others.
                        if *kind == BoxKind::Rename {
                            continue;
                        }
                        if let BoxKind::Snippet(current) = kind {
                            let zoom = cx.global::<Metrics>().zoom;
                            let line = crate::theme::device_line(
                                window,
                                crate::theme::metrics::SNIPPET_BORDER * zoom,
                            );
                            let left = px(crate::theme::metrics::SNIPPET_LEFT_OUTSET * zoom);
                            let color = if *current {
                                theme.snippet_selected_border
                            } else {
                                theme.snippet_border
                            };
                            let (a, b) = if x1 <= x0 {
                                (x0, x0 + prepaint.space_width)
                            } else {
                                (x0 - left, x1)
                            };
                            window.paint_quad(gpui::quad(
                                Bounds::from_corners(
                                    point(row_text_x + a, y),
                                    point(row_text_x + b, y + lh),
                                ),
                                Corners::all(px(0.)),
                                gpui::transparent_black(),
                                line,
                                color,
                                gpui::BorderStyle::Solid,
                            ));
                            continue;
                        }
                        let (color, inset, radius) = match kind {
                            BoxKind::CodeSpan => (
                                code_span_bg(&theme),
                                px(tm.occurrence_inset),
                                px(tm.occurrence_radius),
                            ),
                            BoxKind::Occurrence => (
                                theme.occurrence_bg,
                                px(tm.occurrence_inset),
                                px(tm.occurrence_radius),
                            ),
                            BoxKind::SelectionMatch => (
                                theme.selection_match_bg,
                                px(tm.occurrence_inset),
                                px(tm.occurrence_radius),
                            ),
                            // Fleet washes the other entries as it does the
                            // word under the caret (`#363739`, M10 pass), not
                            // in `editor.rename.entries`.
                            BoxKind::RenameEntry => (
                                theme.occurrence_bg,
                                px(tm.occurrence_inset),
                                px(tm.occurrence_radius),
                            ),
                            BoxKind::Bracket => (theme.brace_match_bg, px(0.), px(0.)),
                            BoxKind::SearchMatch if goto_preview => {
                                (theme.search_result_bg, px(0.), px(tm.occurrence_radius))
                            }
                            BoxKind::SearchMatch => (theme.search_result_bg, px(0.), px(0.)),
                            BoxKind::Problem(_)
                            | BoxKind::Related(_)
                            | BoxKind::Snippet(_)
                            | BoxKind::Rename
                            | BoxKind::Colour(_)
                            | BoxKind::Tag
                            | BoxKind::Typo
                            | BoxKind::Proof(_) => unreachable!(),
                        };
                        window.paint_quad(
                            fill(
                                Bounds::new(
                                    point(row_text_x + x0, y + inset),
                                    size((x1 - x0).max(px(0.)), lh - inset * 2.),
                                ),
                                color,
                            )
                            .corner_radii(Corners::all(radius)),
                        );
                    }
                    // The selections' pieces on this row: one shape per selection
                    // over its rows, ending at each row's last character; an empty
                    // row shows a short stub.
                    let color = if prepaint.focused {
                        theme.selection_focused
                    } else {
                        theme.selection
                    };
                    for piece in selection_pieces.get(ix).into_iter().flatten() {
                        paint_selection_piece(piece, y, lh, color, window);
                    }
                    // The lines under the text, over the selections so they
                    // show on selected text.
                    for (range, kind) in laid.boxes.iter().filter(|(_, k)| k.is_underline()) {
                        let x0 = laid.shaped.x_for_index(range.start);
                        let x1 = laid.shaped.x_for_index(range.end);
                        if let BoxKind::Proof(proof) = kind {
                            paint_proof_line(
                                *proof,
                                row_text_x + x0,
                                row_text_x + x1,
                                y + lh - px(tm.problem_underline_bottom),
                                px(tm.problem_underline),
                                &theme,
                                window,
                            );
                            continue;
                        }
                        // The web pack: a colour's underline, a problem's
                        // thickness and place.
                        if *kind == BoxKind::Typo {
                            let thickness = px(tm.typo_underline);
                            let top = y + lh - thickness - px(tm.typo_underline_bottom);
                            window.paint_quad(fill(
                                Bounds::new(point(row_text_x + x0, top), size(x1 - x0, thickness)),
                                theme.problem_info_underline,
                            ));
                            continue;
                        }
                        // A tag's name: a problem's thickness, in the
                        // name's own colour, under its letters alone.
                        if *kind == BoxKind::Tag {
                            let zoom = tm.problem_underline / 2.;
                            let thickness = px(TAG_UNDERLINE * zoom);
                            let top = y + lh
                                - thickness
                                - px(tm.problem_underline_bottom + TAG_UNDERLINE_RISE * zoom);
                            let color = theme
                                .syntax("tagName.html")
                                .and_then(|s| s.color)
                                .unwrap_or(theme.editor_text);
                            window.paint_quad(fill(
                                Bounds::new(point(row_text_x + x0, top), size(x1 - x0, thickness)),
                                color,
                            ));
                            continue;
                        }
                        if let BoxKind::Colour(rgba) = kind {
                            let thickness = px(tm.problem_underline);
                            let top = y + lh - thickness - px(tm.problem_underline_bottom);
                            window.paint_quad(fill(
                                Bounds::new(point(row_text_x + x0, top), size(x1 - x0, thickness)),
                                swatch_color(*rgba),
                            ));
                            continue;
                        }
                        let underline = match kind {
                            BoxKind::Problem(severity) => Some((severity, false)),
                            BoxKind::Related(severity) => Some((severity, true)),
                            _ => None,
                        };
                        if let Some((severity, related)) = underline {
                            let x1 = if x1 <= x0 {
                                x0 + prepaint.space_width
                            } else {
                                x1
                            };
                            let (color, thickness) = match severity {
                                Severity::Error => {
                                    (theme.problem_error_underline, tm.problem_underline)
                                }
                                Severity::Warning => {
                                    (theme.problem_warning_underline, tm.problem_underline)
                                }
                                Severity::Weak => {
                                    (theme.problem_weak_underline, tm.problem_underline)
                                }
                                // `problem.info` is 1 px thick in Fleet's theme.
                                Severity::Info => {
                                    (theme.problem_info_underline, tm.problem_underline / 2.)
                                }
                            };
                            // M9: a related span's is half as thick.
                            let thickness = px(if related {
                                tm.problem_underline / 2.
                            } else {
                                thickness
                            });
                            let top = y + lh - thickness - px(tm.problem_underline_bottom);
                            window.paint_quad(fill(
                                Bounds::new(point(row_text_x + x0, top), size(x1 - x0, thickness)),
                                color,
                            ));
                            continue;
                        }
                    }
                    // Indent guides: one device pixel at each tab stop before the
                    // indent; the caret block's in `.current` alone (Fleet's
                    // `#555557` at scale 2 is the key's `#FFFFFF43` over the
                    // background, not over the guide's own). A dashed one is dashes from its block's top, so they move
                    // with the text and stay whole across rows.
                    for guide in &laid.guides {
                        let x = text_x + prepaint.space_width * guide.col;
                        let pieces: Vec<(Pixels, Pixels)> = match guide.dashed {
                            None => vec![(px(0.), lh)],
                            Some(rows_down) => {
                                let zoom = cx.global::<Metrics>().zoom;
                                guide_dashes(
                                    lh * rows_down as f32,
                                    lh,
                                    px(crate::theme::metrics::INDENT_GUIDE_DASH * zoom),
                                    px(crate::theme::metrics::INDENT_GUIDE_GAP * zoom),
                                )
                            }
                        };
                        for (top, height) in pieces {
                            let piece = Bounds::new(point(x, y + top), size(device_px, height));
                            let color = if guide.current {
                                theme.indent_guide_current
                            } else {
                                theme.indent_guide
                            };
                            window.paint_quad(fill(piece, color));
                        }
                    }
                    // A block caret sits under the glyph.
                    if prepaint.focused
                        && prepaint.caret_visible
                        && options.caret_shape == CaretShape::Block
                    {
                        for (_, p) in &prepaint.selections {
                            let on_row = p.row == laid.row
                                && (laid.cols.contains(&p.column)
                                    || (p.column == laid.cols.end
                                        && !next_segment_owns(prepaint, laid, p.column)));
                            if on_row {
                                let x = laid.shaped.x_for_index(
                                    laid.line.display_byte_for_char(p.column - laid.cols.start),
                                );
                                window.paint_quad(fill(
                                    Bounds::new(
                                        point(row_text_x + x, y),
                                        size(prepaint.space_width, lh),
                                    ),
                                    theme.editor_caret.opacity(0.5),
                                ));
                            }
                        }
                    }
                });
                // The blame column (M10 git pass): the chunk's bar past the
                // column on every row, its date (right-aligned) and author
                // on the first.
                if let Some(blame) = &laid.blame {
                    let column_x = origin_x - px(tm.blame_width);
                    window.paint_quad(fill(
                        Bounds::new(
                            point(origin_x + px(tm.blame_bar_x), y),
                            size(px(tm.blame_bar_width), lh),
                        ),
                        blame.color,
                    ));
                    if let Some(date) = &blame.date {
                        let x = column_x + px(tm.blame_date_width) - date.width;
                        let _ = date.paint(point(x, y), lh, TextAlign::Left, None, window, cx);
                    }
                    if let Some(author) = &blame.author {
                        let x = column_x + px(tm.blame_author_x);
                        let _ = author.paint(point(x, y), lh, TextAlign::Left, None, window, cx);
                    }
                }
                // Line number, right-aligned in the gutter. The hovered row
                // shows the breakpoint hint in its place: Fleet leaves the
                // number out there (fifteenth pass, the `fold` scene).
                // M8: a breakpoint takes the number's place the same way
                // (batch 13). Fleet draws no execution arrow.
                // M9: not over a gutter mark, which takes the click there.
                // Once a line: a wrapped line's later rows show no hint.
                let hinted = !laid.continuation
                    && options.show_breakpoints
                    && prepaint.gutter_hovered
                    && prepaint.hovered_row == Some(laid.row)
                    && laid.mark.is_none();
                let breakpoint = prepaint.breakpoint_on(laid);
                let marked = breakpoint.is_some();
                // M12: the bookmark, in the fold column or over the number.
                let bookmark_spot = laid
                    .bookmark
                    .then(|| {
                        bookmarks::spot(
                            laid.chevron.is_some() || (laid.run_icon && options.run_after_numbers),
                            marked
                                || hinted
                                || laid.mark.is_some()
                                || (laid.run_icon && !options.run_after_numbers),
                        )
                    })
                    .flatten();
                let over_number = bookmark_spot == Some(bookmarks::Spot::Icon);
                if let Some(number) = laid
                    .number
                    .as_ref()
                    .filter(|_| !hinted && !marked && !over_number)
                {
                    let _ = number.paint(
                        point(number_right - number.width, y),
                        lh,
                        TextAlign::Left,
                        None,
                        window,
                        cx,
                    );
                }
                // The run icon (M6, batch 11): `icon.background.green` in a 16 px
                // box in place of the number, or after it (`ff.runIconsAfterLineNumbers`).
                // A breakpoint in the same place hides it (M8).
                if laid.run_icon && (options.run_after_numbers || !marked) {
                    let x = if options.run_after_numbers {
                        number_right + px(4.)
                    } else {
                        origin_x + px(tm.run_icon_x)
                    };
                    let icon_bounds = Bounds::new(
                        point(x, y + (lh - px(tm.icon_size)) / 2.),
                        size(px(tm.icon_size), px(tm.icon_size)),
                    );
                    let _ = window.paint_svg(
                        icon_bounds,
                        "icons/weep/run-gutter.svg".into(),
                        None,
                        gpui::TransformationMatrix::unit(),
                        theme.icon_green,
                        cx,
                    );
                }
                // M9: the gutter mark in the run icon's place (a row with a
                // run icon has none; a breakpoint hides it).
                if let Some(kind) = laid.mark.filter(|_| !marked) {
                    let x = if options.run_after_numbers {
                        number_right + px(4.)
                    } else {
                        origin_x + px(tm.run_icon_x)
                    };
                    let (path, _, color) = annotate::mark_look(kind, &theme);
                    let _ = window.paint_svg(
                        Bounds::new(
                            point(x, y + (lh - px(tm.icon_size)) / 2.),
                            size(px(tm.icon_size), px(tm.icon_size)),
                        ),
                        path.into(),
                        None,
                        gpui::TransformationMatrix::unit(),
                        color,
                        cx,
                    );
                }
                // The hovered row shows the breakpoint hint: a filled circle at
                // 21.3 (batch 5; the `fold` scene showed no wash under the chevron).
                // M8: a breakpoint is drawn in the hint's place and size
                // (batch 13: 11.2 across, its centre 27 in); on the execution
                // point's row it stays, with no arrow over it.
                let d = px(tm.breakpoint_hint_size);
                let spot = point(origin_x + px(tm.breakpoint_hint_x) + d / 2., y + lh / 2.);
                if let Some(look) = breakpoint {
                    paint_breakpoint(window, spot, d, look, &theme);
                } else if hinted {
                    let hint = Bounds::new(
                        point(origin_x + px(tm.breakpoint_hint_x), y + (lh - d) / 2.),
                        size(d, d),
                    );
                    window.paint_quad(
                        fill(hint, theme.breakpoint_hint).corner_radii(Corners::all(d / 2.)),
                    );
                }
                if let Some(spot) = bookmark_spot {
                    let x = match spot {
                        bookmarks::Spot::Fold => origin_x + px(tm.fold_chevron_x),
                        bookmarks::Spot::Icon => origin_x + px(tm.run_icon_x),
                    };
                    if let Some(mnemonic) = laid.mnemonic {
                        // WEEP's chip: the character on the bookmark's yellow
                        // (`bookmarks_tool::mnemonic_chip`, the same parts).
                        use crate::bookmarks_tool::{MNEMONIC_BOX, MNEMONIC_FONT, MNEMONIC_RADIUS};
                        let side = px(tm.icon_size * MNEMONIC_BOX);
                        let chip = Bounds::new(
                            point(x + (px(tm.icon_size) - side) / 2., y + (lh - side) / 2.),
                            size(side, side),
                        );
                        window.paint_quad(
                            fill(chip, theme.icon_yellow)
                                .corner_radii(Corners::all(px(tm.icon_size * MNEMONIC_RADIUS))),
                        );
                        let g = shape_glyph(
                            &mnemonic.to_string(),
                            theme.background_primary,
                            &theme,
                            tm.icon_size * MNEMONIC_FONT,
                            &options,
                            window,
                        );
                        let _ = g.paint(
                            point(x + (px(tm.icon_size) - g.width) / 2., chip.origin.y),
                            side,
                            TextAlign::Left,
                            None,
                            window,
                            cx,
                        );
                    } else {
                        let _ = window.paint_svg(
                            Bounds::new(
                                point(x, y + (lh - px(tm.icon_size)) / 2.),
                                size(px(tm.icon_size), px(tm.icon_size)),
                            ),
                            bookmarks::ICON.into(),
                            None,
                            gpui::TransformationMatrix::unit(),
                            theme.icon_yellow,
                            cx,
                        );
                    }
                }
                // The fold chevron in its 16 px box (batch 5).
                if let Some(folded) = laid.chevron {
                    let box_origin = point(
                        origin_x + px(tm.fold_chevron_x),
                        y + (lh - px(tm.icon_size)) / 2.,
                    );
                    let chevron_bounds =
                        Bounds::new(box_origin, size(px(tm.icon_size), px(tm.icon_size)));
                    let path: SharedString = if folded {
                        "icons/expui/general/chevronRight.svg".into()
                    } else {
                        "icons/expui/general/chevronDown.svg".into()
                    };
                    let _ = window.paint_svg(
                        chevron_bounds,
                        path,
                        None,
                        gpui::TransformationMatrix::unit(),
                        theme.fold_icon,
                        cx,
                    );
                }
                window.with_content_mask(Some(text_mask), |window| {
                    // Whitespace marks under the text: a dot centred in each
                    // space's cell.
                    if prepaint.space_glyph.is_some() {
                        let d = px(tm.whitespace_dot);
                        for b in &laid.spaces {
                            let x0 = laid.shaped.x_for_index(*b);
                            let x1 = laid.shaped.x_for_index(*b + 1);
                            let centre = point(row_text_x + (x0 + x1) / 2., y + lh / 2.);
                            window.paint_quad(
                                fill(
                                    Bounds::new(centre - point(d / 2., d / 2.), size(d, d)),
                                    theme.whitespace_indicator,
                                )
                                .corner_radii(d / 2.),
                            );
                        }
                    }
                    if let Some(arrow) = &prepaint.tab_glyph {
                        for t in &laid.tab_marks {
                            let x = laid.shaped.x_for_index(*t);
                            let _ = arrow.paint(
                                point(row_text_x + x, y),
                                lh,
                                TextAlign::Left,
                                None,
                                window,
                                cx,
                            );
                        }
                    }
                    let _ = laid.shaped.paint(
                        point(row_text_x, y),
                        lh,
                        TextAlign::Left,
                        None,
                        window,
                        cx,
                    );
                    // The folded mark and the block's last row after it.
                    if let Some(folded) = &laid.folded {
                        let x = row_text_x + laid.shaped.x_for_index(folded.at);
                        let w = prepaint.space_width * tm.folded_mark_cells;
                        window.paint_quad(
                            fill(Bounds::new(point(x, y), size(w, lh)), theme.folded_mark_bg)
                                .corner_radii(Corners::all(px(tm.folded_mark_radius))),
                        );
                        let _ = folded.mark.paint(
                            point(x + (w - folded.mark.width) / 2., y),
                            lh,
                            TextAlign::Left,
                            None,
                            window,
                            cx,
                        );
                        let _ = folded.tail.paint(
                            point(x + w, y),
                            lh,
                            TextAlign::Left,
                            None,
                            window,
                            cx,
                        );
                    }
                    // The soft wrap's marks beside the row's text.
                    if laid.wrap_marks != (false, false) {
                        wrap_marks::paint_fleet(
                            &wrap_marks::RowMarks {
                                start: laid.wrap_marks.0,
                                end: laid.wrap_marks.1,
                                text_x: row_text_x,
                                text_width: laid_text_width(laid, prepaint.space_width, &tm),
                                y,
                                line_height: lh,
                                cell: prepaint.space_width,
                                color: theme.whitespace_indicator,
                            },
                            window,
                            cx,
                        );
                    }
                    // M9: the row's notes after its last glyph.
                    if let Some((x, note)) = &laid.end_note {
                        let _ = note.paint(
                            point(row_text_x + *x, y),
                            lh,
                            TextAlign::Left,
                            None,
                            window,
                            cx,
                        );
                    }
                    // The carets.
                    if prepaint.focused && prepaint.caret_visible {
                        for (_, p) in &prepaint.selections {
                            let on_row = p.row == laid.row
                                && (laid.cols.contains(&p.column)
                                    || (p.column == laid.cols.end
                                        && !next_segment_owns(prepaint, laid, p.column)));
                            if !on_row {
                                continue;
                            }
                            let x = laid.shaped.x_for_index(
                                laid.line.display_byte_for_char(p.column - laid.cols.start),
                            ) + glide_offset.x;
                            let y = y + glide_offset.y;
                            match options.caret_shape {
                                CaretShape::Line => window.paint_quad(fill(
                                    Bounds::new(
                                        point(row_text_x + x, y),
                                        size(px(tm.caret_width), lh),
                                    ),
                                    theme.editor_caret,
                                )),
                                CaretShape::Underline => window.paint_quad(fill(
                                    Bounds::new(
                                        point(row_text_x + x, y + lh - px(tm.caret_width)),
                                        size(prepaint.space_width, px(tm.caret_width)),
                                    ),
                                    theme.editor_caret,
                                )),
                                // 1 px on whole device pixels: 2 at 200 % (M10 pass).
                                CaretShape::Thin => window.paint_quad(fill(
                                    Bounds::new(
                                        point(row_text_x + x, y),
                                        size(crate::theme::device_line(window, 1.), lh),
                                    ),
                                    theme.editor_caret,
                                )),
                                // A frame round the cell, the full line tall (M10 pass:
                                // 461.5-469.5 x 120-142 on line 3, 2 device px strokes).
                                CaretShape::Outline => {
                                    let stroke = crate::theme::device_line(window, 1.);
                                    window.paint_quad(
                                        gpui::outline(
                                            Bounds::new(
                                                point(row_text_x + x, y),
                                                size(prepaint.space_width, lh),
                                            ),
                                            theme.editor_caret,
                                            gpui::BorderStyle::Solid,
                                        )
                                        .border_widths(stroke),
                                    );
                                }
                                CaretShape::Block => {}
                            }
                        }
                    }
                });
            }
            // M10: the rename's frame and pill, over the rows.
            rename::paint_rename(
                &self.editor,
                prepaint,
                bounds,
                text_x,
                text_mask,
                window,
                cx,
            );
            vim::paint_jump_labels(
                &self.editor,
                prepaint,
                bounds,
                text_x,
                text_mask,
                window,
                cx,
            );
            // Code vision rows: the titles with their baseline Fleet's distance
            // below the row's top (gpui centres a line's ascent and descent).
            // Scrolled sideways, they stop at the gutter.
            window.with_content_mask(Some(text_mask), |window| {
                for lens in &prepaint.lenses {
                    let y = bounds.origin.y + prepaint.map.top(lens.display) - prepaint.scroll_y;
                    let h = prepaint.map.height(lens.display);
                    for (ix, (x, shaped)) in lens.entries.iter().enumerate() {
                        if ix > 0 {
                            // The rule between two lenses, in the middle of their gap.
                            let gap = px(tm.code_vision_gap);
                            window.paint_quad(fill(
                                Bounds::new(
                                    point(
                                        text_x + *x - (gap + px(1.)) / 2.,
                                        y + px(tm.code_vision_separator_top),
                                    ),
                                    size(px(1.), px(tm.code_vision_separator_height)),
                                ),
                                theme.interline_separator,
                            ));
                        }
                        let centred = (h - shaped.ascent - shaped.descent) / 2. + shaped.ascent;
                        let dy = px(tm.code_vision_baseline) - centred;
                        let _ = shaped.paint(
                            point(text_x + *x, y + dy),
                            h,
                            TextAlign::Left,
                            None,
                            window,
                            cx,
                        );
                    }
                }
            });
            // Sticky lines over the top rows: the island's background, the row,
            // a 1 device px border under the last and a shadow fading below.
            if sticky_count > 0 {
                let height = lh * sticky_count as f32;
                window.paint_quad(fill(
                    Bounds::new(bounds.origin, size(bounds.size.width, height)),
                    theme.island_background,
                ));
                for (i, s) in prepaint.sticky.iter().enumerate() {
                    let y = bounds.origin.y + lh * i as f32;
                    if let Some(number) = &s.number {
                        let _ = number.paint(
                            point(number_right - number.width, y),
                            lh,
                            TextAlign::Left,
                            None,
                            window,
                            cx,
                        );
                    }
                    window.with_content_mask(Some(text_mask), |window| {
                        let _ =
                            s.shaped
                                .paint(point(text_x, y), lh, TextAlign::Left, None, window, cx);
                    });
                }
                let line_y = bounds.origin.y + height;
                window.paint_quad(fill(
                    Bounds::new(
                        point(bounds.origin.x, line_y),
                        size(bounds.size.width, device_px),
                    ),
                    theme.border,
                ));
                let steps = (tm.sticky_shadow / f32::from(device_px)).round().max(1.) as usize;
                for i in 0..steps {
                    let alpha = 0.25 * (1. - i as f32 / steps as f32);
                    window.paint_quad(fill(
                        Bounds::new(
                            point(bounds.origin.x, line_y + device_px * (i as f32 + 1.)),
                            size(bounds.size.width, device_px),
                        ),
                        theme.shadow_medium.opacity(alpha),
                    ));
                }
            }
            // The scrollbar: a thumb proportional to the view, no track. Fleet's thumb
            // starts at the text area's top and sits flush with the island's right edge;
            // the content it measures includes the overscroll past the last line.
            // While the find bar is open its band is part of the range (Fleet's thumb
            // for `main.rs` shrinks from 522.5 to 495 and starts at 113, M10).
            let (inset, bar_top) = {
                let e = self.editor.read(cx);
                (e.top_inset, e.bar_top.min(bounds.size.height))
            };
            let total = prepaint.map.top(prepaint.total_rows) + prepaint.overscroll + inset;
            // The track starts under the "ide" corner's row (`bar_top`).
            let bar_bounds = Bounds::new(
                point(bounds.origin.x, bounds.origin.y + bar_top),
                size(bounds.size.width, bounds.size.height - bar_top),
            );
            let track_h = bar_bounds.size.height;
            // Under the pointer, or held, the thumb is wider on a track, the colours
            // fading in (`scrollbar.rs`); the track goes under the marks.
            let bar = crate::scrollbar::thumb(
                f32::from(prepaint.scroll_y + inset),
                f32::from(total),
                f32::from(bounds.size.height),
                f32::from(track_h),
                tm.scrollbar_thumb_min,
            )
            .filter(|_| tm.scrollbar_thumb > 0. && self.editor.read(cx).embed.is_none());
            let bar = bar.map(|thumb| {
                let now = std::time::Instant::now();
                let over = prepaint.hitbox.is_hovered(window);
                let shown = options.vertical_bar;
                // VS Code's bar is there while the pointer is over the editor.
                let follows = cx.global::<Metrics>().scrollbar_square > 0.;
                let (look, animating, wake) = self.editor.update(cx, |e, _| {
                    let hovered = e.bar_hovered && over;
                    e.bar.keep(follows && over, now);
                    let look = e.bar.frame(hovered, thumb.start, shown, now);
                    (look, e.bar.animating(shown, now), e.bar.wake_at(shown, now))
                });
                if animating {
                    window.request_animation_frame();
                }
                wake_later(&self.editor, wake, cx);
                let m = cx.global::<Metrics>();
                let shape = crate::scrollbar::Shape::of(tm.scrollbar_thumb, m);
                crate::scrollbar::paint_track(
                    window,
                    bar_bounds,
                    gpui::Axis::Vertical,
                    &look,
                    &shape,
                    &theme,
                );
                (thumb, look, shape)
            });
            // Marks on the scrollbar: a row's place is its top scaled by track over
            // content (batch 5: line 7 at 178 in a 696 px track over 41 + 4 lines).
            if options.scrollbar_marks {
                let mark = |window: &mut Window, row: usize, color: Hsla| {
                    let scale = if total > track_h { track_h / total } else { 1. };
                    let y = bar_bounds.origin.y + (inset + prepaint.map.top(row)) * scale;
                    window.paint_quad(fill(
                        Bounds::new(
                            point(right - px(tm.scrollbar_mark_width), y),
                            size(px(tm.scrollbar_mark_width), px(tm.scrollbar_mark_height)),
                        ),
                        color,
                    ));
                };
                for row in &prepaint.mark_rows {
                    mark(window, *row, theme.search_result_mark);
                }
                for row in &prepaint.caret_mark_rows {
                    mark(window, *row, theme.current_line_mark);
                }
                for (row, severity) in &prepaint.problem_mark_rows {
                    let color = match severity {
                        Severity::Error => theme.problem_error_mark,
                        Severity::Warning => theme.problem_warning_mark,
                        Severity::Weak => theme.problem_weak_mark,
                        Severity::Info => theme.problem_info_underline,
                    };
                    mark(window, *row, color);
                }
            }
            // The thumb goes over the marks: Fleet's translucent thumb lightens a mark
            // under it (`#D49550` shows as `#DAA367`, M10 pass, `find`).
            if let Some((thumb, look, shape)) = bar {
                crate::scrollbar::paint_thumb(
                    window,
                    bar_bounds,
                    gpui::Axis::Vertical,
                    &thumb,
                    &look,
                    &shape,
                    &theme,
                );
            }
            // The bar along the bottom, while a line is longer than the text
            // area: the same thumb and track, along the text area's width.
            let level = self.editor.update(cx, |e, cx| {
                let thumb = e.hbar_thumb(cx)?;
                let now = std::time::Instant::now();
                let over = prepaint.hitbox.is_hovered(window);
                let hovered = e.hbar_hovered && over;
                e.hbar
                    .keep(cx.global::<Metrics>().scrollbar_square > 0. && over, now);
                let shown = options.horizontal_bar;
                let look = e.hbar.frame(hovered, thumb.start, shown, now);
                let wake = e.hbar.wake_at(shown, now);
                Some((
                    thumb,
                    look,
                    e.hbar.animating(shown, now),
                    wake,
                    e.text_area(),
                ))
            });
            if let Some((thumb, look, animating, wake, (left, width))) = level {
                if animating {
                    window.request_animation_frame();
                }
                wake_later(&self.editor, wake, cx);
                let m = cx.global::<Metrics>();
                let shape = crate::scrollbar::Shape {
                    short: 0.,
                    ..crate::scrollbar::Shape::of(tm.scrollbar_thumb, m)
                };
                let area = Bounds::new(
                    point(bounds.origin.x + left, bounds.origin.y),
                    size(width, bounds.size.height),
                );
                crate::scrollbar::paint_track(
                    window,
                    area,
                    gpui::Axis::Horizontal,
                    &look,
                    &shape,
                    &theme,
                );
                crate::scrollbar::paint_thumb(
                    window,
                    area,
                    gpui::Axis::Horizontal,
                    &thumb,
                    &look,
                    &shape,
                    &theme,
                );
            }
        });

        let _ = prepaint.cursor;
        let hitbox = prepaint.hitbox.clone();
        let editor = self.editor.clone();
        window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
            if phase == DispatchPhase::Bubble
                && hitbox.is_hovered(window)
                && event.button == MouseButton::Left
            {
                editor.update(cx, |editor, cx| editor.mouse_down(event, window, cx));
            } else if phase == DispatchPhase::Bubble
                && hitbox.is_hovered(window)
                && event.button == MouseButton::Right
            {
                editor.update(cx, |editor, cx| editor.right_click(event, window, cx));
            }
        });
        let editor = self.editor.clone();
        window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
            if phase != DispatchPhase::Bubble {
                return;
            }
            if event.pressed_button == Some(MouseButton::Left) {
                editor.update(cx, |editor, cx| editor.mouse_drag(event, window, cx));
            } else {
                editor.update(cx, |editor, cx| editor.mouse_hover(event.position, cx));
            }
        });
        let editor = self.editor.clone();
        window.on_mouse_event(move |event: &MouseUpEvent, phase, _window, cx| {
            if phase == DispatchPhase::Bubble && event.button == MouseButton::Left {
                editor.update(cx, |editor, cx| editor.mouse_up(event, cx));
            }
        });
        let hitbox = prepaint.hitbox.clone();
        let editor = self.editor.clone();
        // The editor glides its own scroll; a hosted one leaves the wheel
        // to its host's list.
        if self.editor.read(cx).embed.is_none() {
            crate::wheel::raw(&hitbox, window, cx);
        }
        window.on_mouse_event(move |event: &ScrollEvent, phase, window, cx| {
            if phase == DispatchPhase::Bubble && hitbox.should_handle_scroll(window) {
                editor.update(cx, |editor, cx| editor.scroll(event, cx));
            }
        });
    }
}

/// Fills whole cells from `x0` to `x1`, `h` high from `y`, with both edges
/// on device pixels so neighbouring rows meet without a seam.
fn fill_cells(window: &mut Window, x0: Pixels, x1: Pixels, y: Pixels, h: Pixels, color: Hsla) {
    let sn = |window: &Window, v: Pixels| px(skin::snap(window, f32::from(v)));
    let (a, b) = (sn(window, x0), sn(window, x1));
    let (top, bottom) = (sn(window, y), sn(window, y + h));
    if b > a && bottom > top {
        window.paint_quad(fill(
            Bounds::from_corners(point(a, top), point(b, bottom)),
            color,
        ));
    }
}

/// A problem's underline in the tui skin: a stroke along the bottom of its
/// cells, straight for errors, dashed for warnings (a cell on, half off)
/// and dotted for weak warnings and infos.
#[allow(clippy::too_many_arguments)]
fn paint_underline(
    window: &mut Window,
    x0: Pixels,
    x1: Pixels,
    y: Pixels,
    cell: Cell,
    t: Pixels,
    severity: Severity,
    color: Hsla,
) {
    let (on, period) = match severity {
        Severity::Error => (x1 - x0, x1 - x0),
        Severity::Warning => (px(cell.w), px(cell.w * 1.5)),
        Severity::Weak | Severity::Info => (t * 2., t * 4.),
    };
    if period <= px(0.) {
        return;
    }
    let mut x = x0;
    while x < x1 {
        fill_cells(window, x, (x + on).min(x1), y, t, color);
        x += period;
    }
}

/// The tui skin's paint: the Fleet branch's layers on the cell grid. The
/// gutter is whole cells (`▶`/`○`, the numbers, the line-status cell, `▾ ▸`
/// or `↪`), every wash and box fills whole cells without radius or inset,
/// the guides run through cell centres, the carets are drawn on cells, and
/// the sticky lines end in a rule instead of a shadow. The scroll bar and
/// its marks are the frame's right edge (`EditorView::tui_edges`).
fn paint_tui(
    editor: &Entity<EditorView>,
    cell: Cell,
    bounds: Bounds<Pixels>,
    prepaint: &Prepaint,
    buffer_rows: &[(usize, usize)],
    window: &mut Window,
    cx: &mut App,
) {
    let theme = cx.global::<Theme>().clone();
    let m = *cx.global::<Metrics>();
    let tm = prepaint.tm;
    let options = &prepaint.options;
    let lh = px(cell.h);
    let (marker_rows, marker_block_rows) = editor.update(cx, |e, cx| {
        let blocks = e.marker_blocks(cx);
        (markers::washed_rows(&blocks), markers::block_rows(&blocks))
    });
    let w = px(cell.w);
    let t = px(skin::stroke(window, &m));
    let sn = |window: &Window, v: Pixels| px(skin::snap(window, f32::from(v)));
    let origin_x = bounds.origin.x + prepaint.text_offset;
    let text_left = origin_x + px(tm.gutter_width);
    let text_x = text_left - prepaint.scroll_x;
    let right = bounds.origin.x + bounds.size.width;
    let number_right = origin_x + px(tm.gutter_number_right);
    let status_x = origin_x + px(tm.line_status_x);
    let fold_x = origin_x + px(tm.fold_chevron_x);
    // Text scrolled sideways never runs under the gutter.
    let text_mask = ContentMask {
        bounds: Bounds::from_corners(point(text_left, bounds.origin.y), bounds.bottom_right()),
    };
    let glyph = |text: &str, color: Hsla, window: &mut Window| {
        shape_glyph(text, color, &theme, cell.font_size, options, window)
    };
    let run_glyph = glyph("▶", theme.icon_green, window);
    let hint_glyph = glyph("○", theme.breakpoint_hint, window);
    // M8: breakpoints `●` (grey when unbound) and `○` disabled; no
    // execution arrow (Fleet draws none, batch 13).
    let breakpoint_glyph = glyph("●", theme.breakpoint, window);
    let disabled_glyph = glyph("○", theme.breakpoint, window);
    let unverified_glyph = glyph("●", theme.breakpoint_unverified, window);
    let open_glyph = glyph("▾", theme.fold_icon, window);
    let folded_glyph = glyph("▸", theme.fold_icon, window);
    let wrap_glyph = glyph("↪", theme.text_tertiary, window);
    let wrap_start_glyph = glyph(wrap_marks::TUI_START, theme.whitespace_indicator, window);
    let wrap_end_glyph = glyph(wrap_marks::TUI_END, theme.whitespace_indicator, window);
    // M12: a bookmark, `■` in the bookmark's yellow.
    let bookmark_glyph = glyph(bookmarks::GLYPH, theme.icon_yellow, window);
    // A bookmark with a mnemonic: its cell filled with the bookmark's
    // yellow, the character on it in the background's colour.
    let mnemonic_cell = |mnemonic: Option<char>, x: Pixels, y: Pixels, window: &mut Window| {
        let mnemonic = mnemonic?;
        window.paint_quad(fill(
            Bounds::new(point(x, y), size(w, lh)),
            theme.icon_yellow,
        ));
        Some(glyph(
            &mnemonic.to_string(),
            theme.background_primary,
            window,
        ))
    };
    let in_cell = |g: &ShapedLine, x: Pixels| x + ((w - g.width) / 2.).max(px(0.));
    let (hunks, status_popup, status_hovered, commit_rows) = {
        let e = editor.read(cx);
        let hovered = e
            .blame
            .as_ref()
            .filter(|_| e.blame_hovered)
            .and_then(|lines| lines.get(e.hovered_row?))
            .filter(|l| !l.uncommitted)
            .map(|l| l.short_id.clone());
        let commit_rows: Vec<bool> = prepaint
            .rows
            .iter()
            .map(|r| {
                hovered.as_ref().is_some_and(|id| {
                    e.blame
                        .as_ref()
                        .and_then(|lines| lines.get(r.row))
                        .is_some_and(|l| l.short_id == *id)
                })
            })
            .collect();
        (
            e.document.read(cx).hunks.clone(),
            e.status_popup,
            e.status_hovered,
            commit_rows,
        )
    };
    let caret_rows: Vec<usize> = prepaint.selections.iter().map(|(_, p)| p.row).collect();
    let caret_on = |laid: &LaidOutRow, column: usize, row: usize| {
        row == laid.row
            && (laid.cols.contains(&column)
                || (column == laid.cols.end && !next_segment_owns(prepaint, laid, column)))
    };
    let show_caret = prepaint.focused && prepaint.caret_visible;
    // `editor.guides`: the rulers on their columns' left edges.
    if options.show_guides {
        window.with_content_mask(Some(text_mask), |window| {
            for col in &options.guides {
                let x = sn(window, text_x + w * *col as f32);
                fill_cells(
                    window,
                    x,
                    x + t,
                    bounds.origin.y,
                    bounds.size.height,
                    theme.indent_guide,
                );
            }
        });
    }
    // Vim's `~` in the gutter's first cell.
    paint_end_marks(prepaint, bounds, origin_x, lh, window, cx);
    for (i, (laid, (line_start, line_end))) in prepaint
        .rows
        .iter()
        .zip(buffer_rows.iter().copied())
        .enumerate()
    {
        let y = bounds.origin.y + prepaint.map.top(laid.display) - prepaint.scroll_y;
        let row_text_x = text_x + px(laid.wrap_x);
        // M10: a marker block's rows fill their cells `diff.conflict`.
        if marker_rows.binary_search(&laid.row).is_ok() {
            fill_cells(
                window,
                bounds.origin.x,
                right,
                y,
                lh,
                theme.diff_conflict_bg,
            );
        }
        // The current line: the row's whole cells, gutter included.
        if options.active_line
            && caret_rows.contains(&laid.row)
            && (!options.active_row || caret_on_display_row(prepaint, laid))
        {
            let color = if prepaint.focused {
                theme.current_line_focused
            } else {
                theme.current_line
            };
            fill_cells(window, bounds.origin.x, right, y, lh, color);
        }
        // M8: the execution point's line, its whole row of cells.
        if let Some(top) = prepaint.execution_on(laid) {
            fill_cells(
                window,
                bounds.origin.x,
                right,
                y,
                lh,
                execution_wash(&theme, top),
            );
        }
        // The open hunk's rows wash across the text.
        if let Some(hunk) = status_popup.and_then(|ix| hunks.get(ix)) {
            if hunk.rows > 0 && hunk_covers(hunk, laid.row) {
                fill_cells(window, text_left, right, y, lh, theme.git_hunk_wash);
            }
        }
        window.with_content_mask(Some(text_mask), |window| {
            // Occurrences, the bracket pair and the find matches.
            for (range, kind) in &laid.boxes {
                let color = match kind {
                    BoxKind::CodeSpan => code_span_bg(&theme),
                    BoxKind::Occurrence => theme.occurrence_bg,
                    BoxKind::SelectionMatch => theme.selection_match_bg,
                    BoxKind::RenameEntry => theme.rename_entries_bg,
                    BoxKind::Bracket => theme.brace_match_bg,
                    BoxKind::SearchMatch => theme.search_result_bg,
                    BoxKind::Problem(_)
                    | BoxKind::Related(_)
                    | BoxKind::Snippet(_)
                    | BoxKind::Rename
                    | BoxKind::Colour(_)
                    | BoxKind::Tag
                    | BoxKind::Typo
                    | BoxKind::Proof(_) => continue,
                };
                let x0 = laid.shaped.x_for_index(range.start);
                let x1 = laid.shaped.x_for_index(range.end);
                fill_cells(window, row_text_x + x0, row_text_x + x1, y, lh, color);
            }
            // M10: a snippet's tabstops, a stroke along the bottom of their
            // cells as the inline rename's field has (an empty one a cell
            // wide), in `snippet`'s or `snippet.selected`'s border colour.
            for (range, kind) in &laid.boxes {
                let BoxKind::Snippet(current) = kind else {
                    continue;
                };
                let x0 = laid.shaped.x_for_index(range.start);
                let x1 = laid.shaped.x_for_index(range.end);
                let x1 = if x1 <= x0 { x0 + w } else { x1 };
                let color = if *current {
                    theme.snippet_selected_border
                } else {
                    theme.snippet_border
                };
                let line_y = sn(window, y + lh) - t;
                fill_cells(window, row_text_x + x0, row_text_x + x1, line_y, t, color);
            }
            // The selections: whole cells to the last char, one cell more
            // when the line break is selected (the only cell of an empty row).
            for (sel, _) in &prepaint.selections {
                let chars = line_start..line_end;
                let sel = inlay::selection_on_row(&sel.range(), &chars, laid.continues);
                let Some(sel) = sel else {
                    continue;
                };
                let bytes = laid.line.selected_bytes(&sel);
                let x0 = laid.shaped.x_for_index(bytes.start);
                let mut x1 = laid.shaped.x_for_index(bytes.end);
                if sel.after && laid.folded.is_none() {
                    x1 += w;
                }
                let color = if prepaint.focused {
                    theme.selection_focused
                } else {
                    theme.selection
                };
                fill_cells(window, row_text_x + x0, row_text_x + x1, y, lh, color);
            }
            // Indent guides through the centre of each level's first cell.
            for guide in &laid.guides {
                let (col, current) = (&guide.col, &guide.current);
                let x = sn(window, text_x + w * *col + w / 2.) - t / 2.;
                let color = if *current {
                    theme.indent_guide_current
                } else {
                    theme.indent_guide
                };
                fill_cells(window, x, x + t, y, lh, color);
            }
        });
        // The blame column: the hovered commit's rows filled, the label on
        // each chunk's first row.
        if let Some(blame) = &laid.blame {
            let column_x = origin_x - px(tm.blame_width);
            if commit_rows.get(i).copied().unwrap_or(false) {
                fill_cells(window, column_x, origin_x - w, y, lh, theme.git_blame_bg);
            }
            if let Some(date) = &blame.date {
                let _ = date.paint(point(column_x, y), lh, TextAlign::Left, None, window, cx);
            }
            if let Some(author) = &blame.author {
                let x = column_x + px(tm.blame_author_x);
                let _ = author.paint(point(x, y), lh, TextAlign::Left, None, window, cx);
            }
        }
        if let Some(number) = &laid.number {
            let _ = number.paint(
                point(number_right - number.width, y),
                lh,
                TextAlign::Left,
                None,
                window,
                cx,
            );
        }
        // The first cell: a breakpoint, the run icon, else the breakpoint
        // hint on hover.
        let first = match prepaint.breakpoint_on(laid) {
            Some(Look::Enabled) => Some(&breakpoint_glyph),
            Some(Look::Disabled) => Some(&disabled_glyph),
            Some(Look::Unverified) => Some(&unverified_glyph),
            None => None,
        };
        // M12: the bookmark in the fold cell, else in the first cell when
        // that holds nothing but the hint.
        let bookmark_spot = laid
            .bookmark
            .then(|| {
                bookmarks::spot(
                    laid.chevron.is_some(),
                    first.is_some() || laid.run_icon || laid.mark.is_some(),
                )
            })
            .flatten();
        if let Some(g) = first {
            let _ = g.paint(
                point(in_cell(g, origin_x), y),
                lh,
                TextAlign::Left,
                None,
                window,
                cx,
            );
        } else if laid.run_icon {
            let _ = run_glyph.paint(
                point(in_cell(&run_glyph, origin_x), y),
                lh,
                TextAlign::Left,
                None,
                window,
                cx,
            );
        } else if let Some(kind) = laid.mark {
            // M9: the gutter mark, `↓`, `↑` or `∞`.
            let (_, text, color) = annotate::mark_look(kind, &theme);
            let g = glyph(text, color, window);
            let _ = g.paint(
                point(in_cell(&g, origin_x), y),
                lh,
                TextAlign::Left,
                None,
                window,
                cx,
            );
        } else if bookmark_spot == Some(bookmarks::Spot::Icon) {
            let g = mnemonic_cell(laid.mnemonic, origin_x, y, window);
            let g = g.as_ref().unwrap_or(&bookmark_glyph);
            let _ = g.paint(
                point(in_cell(g, origin_x), y),
                lh,
                TextAlign::Left,
                None,
                window,
                cx,
            );
        } else if !laid.continuation
            && options.show_breakpoints
            && prepaint.gutter_hovered
            && prepaint.hovered_row == Some(laid.row)
        {
            let _ = hint_glyph.paint(
                point(in_cell(&hint_glyph, origin_x), y),
                lh,
                TextAlign::Left,
                None,
                window,
                cx,
            );
        }
        // M9: the coverage stripe, the line-status cell's right third
        // (under the cell-wide bar of a hovered or open hunk).
        if let Some(covered) = laid.coverage {
            let x = origin_x + px(tm.coverage_x);
            fill_cells(
                window,
                x,
                x + px(tm.coverage_width),
                y,
                lh,
                annotate::coverage_color(covered, &theme),
            );
        }
        // The line-status cell: a third of it for added and modified rows
        // (all of it under the pointer or with its popup open), a wedge on
        // the bottom edge where lines were deleted.
        // M10: a marker block's rows have the conflict's cell instead.
        if marker_rows.binary_search(&laid.row).is_ok() {
            fill_cells(
                window,
                status_x,
                status_x + w / 3.,
                y,
                lh,
                theme.git_conflict_bg,
            );
        }
        for (ix, hunk) in hunks.iter().enumerate() {
            if marker_block_rows.binary_search(&laid.row).is_ok() {
                break;
            }
            let color = match hunk.kind {
                weep_git::HunkKind::Added => theme.git_added_bg,
                weep_git::HunkKind::Modified => theme.git_modified_bg,
                weep_git::HunkKind::Deleted => theme.git_deleted_bg,
            };
            let wide = status_popup == Some(ix) || status_hovered == Some(ix);
            if hunk.rows > 0 && hunk_covers(hunk, laid.row) {
                let width = if wide { w } else { w / 3. };
                fill_cells(window, status_x, status_x + width, y, lh, color);
            } else if tui_deletion_on(hunk, laid.row) && !laid.continuation {
                let h = sn(window, if wide { lh / 4. } else { lh / 8. }).max(t * 2.);
                let top = if hunk.row == 0 { y } else { y + lh - h };
                fill_cells(window, status_x, status_x + w, top, h, color);
            }
        }
        // The fold cell: `▾` open (on hover), `▸` folded; `↪` on a wrapped
        // line's continuation rows.
        let mnemonic_glyph;
        let fold_mark = match laid.chevron {
            Some(true) => Some(&folded_glyph),
            Some(false) => Some(&open_glyph),
            // (Not where the row shows its own mark before its text.)
            None if laid.continuation && !laid.wrap_marks.0 => Some(&wrap_glyph),
            None if bookmark_spot == Some(bookmarks::Spot::Fold) => {
                mnemonic_glyph = mnemonic_cell(laid.mnemonic, fold_x, y, window);
                Some(mnemonic_glyph.as_ref().unwrap_or(&bookmark_glyph))
            }
            None => None,
        };
        if let Some(g) = fold_mark {
            let _ = g.paint(
                point(in_cell(g, fold_x), y),
                lh,
                TextAlign::Left,
                None,
                window,
                cx,
            );
        }
        window.with_content_mask(Some(text_mask), |window| {
            if let Some(dot) = &prepaint.space_glyph {
                for b in &laid.spaces {
                    let x = laid.shaped.x_for_index(*b);
                    let _ = dot.paint(
                        point(row_text_x + x, y),
                        lh,
                        TextAlign::Left,
                        None,
                        window,
                        cx,
                    );
                }
            }
            if let Some(arrow) = &prepaint.tab_glyph {
                for tab in &laid.tab_marks {
                    let x = laid.shaped.x_for_index(*tab);
                    let _ = arrow.paint(
                        point(row_text_x + x, y),
                        lh,
                        TextAlign::Left,
                        None,
                        window,
                        cx,
                    );
                }
            }
            let _ = laid
                .shaped
                .paint(point(row_text_x, y), lh, TextAlign::Left, None, window, cx);
            // The folded block: `⋯` in one filled cell, then the block's tail.
            if let Some(folded) = &laid.folded {
                let x = row_text_x + laid.shaped.x_for_index(folded.at);
                fill_cells(window, x, x + w, y, lh, theme.folded_mark_bg);
                let _ = folded.mark.paint(
                    point(in_cell(&folded.mark, x), y),
                    lh,
                    TextAlign::Left,
                    None,
                    window,
                    cx,
                );
                let _ = folded
                    .tail
                    .paint(point(x + w, y), lh, TextAlign::Left, None, window, cx);
            }
            // The soft wrap's marks: `↪` before the row's text, `↩` after it.
            if laid.wrap_marks != (false, false) {
                wrap_marks::paint_tui(
                    &wrap_marks::RowMarks {
                        start: laid.wrap_marks.0,
                        end: laid.wrap_marks.1,
                        text_x: row_text_x,
                        text_width: laid_text_width(laid, prepaint.space_width, &tm),
                        y,
                        line_height: lh,
                        cell: px(cell.w),
                        color: theme.whitespace_indicator,
                    },
                    &wrap_start_glyph,
                    &wrap_end_glyph,
                    window,
                    cx,
                );
            }
            // M9: the row's notes after its last glyph.
            if let Some((x, note)) = &laid.end_note {
                let _ = note.paint(
                    point(row_text_x + *x, y),
                    lh,
                    TextAlign::Left,
                    None,
                    window,
                    cx,
                );
            }
            // The web pack: a colour's stroke along the bottom of its cells,
            // in the colour itself, under a problem's on the same cells.
            for (range, kind) in &laid.boxes {
                let BoxKind::Colour(rgba) = kind else {
                    continue;
                };
                let x0 = laid.shaped.x_for_index(range.start);
                let x1 = laid.shaped.x_for_index(range.end);
                let line_y = sn(window, y + lh) - t;
                paint_underline(
                    window,
                    row_text_x + x0,
                    row_text_x + x1,
                    line_y,
                    cell,
                    t,
                    Severity::Error,
                    swatch_color(*rgba),
                );
            }
            // Problems: a stroke along the bottom of their cells; a related
            // span's (M9) dotted, whatever its severity.
            for (range, kind) in &laid.boxes {
                let (severity, related) = match kind {
                    BoxKind::Problem(severity) => (severity, false),
                    BoxKind::Related(severity) => (severity, true),
                    // Fleet's spellchecker: `problem.info`'s line.
                    BoxKind::Typo => (&Severity::Info, false),
                    // No wave on the grid: the same stroke.
                    BoxKind::Proof(_) => (&Severity::Info, false),
                    _ => continue,
                };
                let x0 = laid.shaped.x_for_index(range.start);
                let x1 = laid.shaped.x_for_index(range.end);
                let x1 = if x1 <= x0 { x0 + w } else { x1 };
                let color = match severity {
                    Severity::Error => theme.problem_error_underline,
                    Severity::Warning => theme.problem_warning_underline,
                    Severity::Weak => theme.problem_weak_underline,
                    Severity::Info => theme.problem_info_underline,
                };
                let line_y = sn(window, y + lh) - t;
                paint_underline(
                    window,
                    row_text_x + x0,
                    row_text_x + x1,
                    line_y,
                    cell,
                    t,
                    if related { Severity::Info } else { *severity },
                    color,
                );
            }
            // The carets, on cells: a bar of two strokes at the cell's left
            // edge, the cell filled with its char redrawn in the background
            // colour, or the cell's bottom fifth.
            if !show_caret {
                return;
            }
            for (_, p) in &prepaint.selections {
                if !caret_on(laid, p.column, p.row) {
                    continue;
                }
                let byte = laid.line.display_byte_for_char(p.column - laid.cols.start);
                let x = row_text_x + laid.shaped.x_for_index(byte);
                match options.caret_shape {
                    CaretShape::Line | CaretShape::Thin => {
                        let x = sn(window, x);
                        fill_cells(window, x, x + t * 2., y, lh, theme.editor_caret);
                    }
                    CaretShape::Underline => {
                        let h = sn(window, lh / 5.).max(t);
                        fill_cells(window, x, x + w, y + lh - h, h, theme.editor_caret);
                    }
                    CaretShape::Block | CaretShape::Outline => {
                        fill_cells(window, x, x + w, y, lh, theme.editor_caret);
                        let ch = laid.line.text[byte.min(laid.line.text.len())..]
                            .chars()
                            .next()
                            .filter(|c| !c.is_whitespace() && laid.folded.is_none());
                        if let Some(ch) = ch {
                            let g = shape_glyph(
                                &ch.to_string(),
                                theme.island_background,
                                &theme,
                                cell.font_size,
                                options,
                                window,
                            );
                            let _ = g.paint(point(x, y), lh, TextAlign::Left, None, window, cx);
                        }
                    }
                }
            }
        });
    }
    // Code vision rows: a whole row of cells, the titles in the line's
    // columns from its first non-blank one (`docs/tui-skin.md`); between
    // two entries, a server's or the author's, a line through the centre
    // of the middle one of the three cells that part them, the row's height
    // (Fleet's rule between two lenses, in `editor.interline.separator`).
    window.with_content_mask(Some(text_mask), |window| {
        for lens in &prepaint.lenses {
            let y = bounds.origin.y + prepaint.map.top(lens.display) - prepaint.scroll_y;
            for (ix, (x, shaped)) in lens.entries.iter().enumerate() {
                if ix > 0 {
                    let cell_x = text_x + *x - w * 2.;
                    skin::paint_vline(
                        window,
                        f32::from(cell_x),
                        f32::from(y),
                        f32::from(y + lh),
                        cell,
                        theme.interline_separator,
                        &m,
                    );
                }
                let _ = shaped.paint(point(text_x + *x, y), lh, TextAlign::Left, None, window, cx);
            }
        }
    });
    // Sticky lines: the top rows on the editor's background, a rule along
    // the last one's bottom edge, no shadow.
    // M10: the rename's stroke and pill, over the rows.
    rename::paint_rename(editor, prepaint, bounds, text_x, text_mask, window, cx);
    vim::paint_jump_labels(editor, prepaint, bounds, text_x, text_mask, window, cx);
    let sticky = prepaint.sticky.len();
    if sticky > 0 {
        let height = lh * sticky as f32;
        fill_cells(
            window,
            bounds.origin.x,
            right,
            bounds.origin.y,
            height,
            theme.island_background,
        );
        for (i, s) in prepaint.sticky.iter().enumerate() {
            let y = bounds.origin.y + lh * i as f32;
            if let Some(number) = &s.number {
                let _ = number.paint(
                    point(number_right - number.width, y),
                    lh,
                    TextAlign::Left,
                    None,
                    window,
                    cx,
                );
            }
            window.with_content_mask(Some(text_mask), |window| {
                let _ = s
                    .shaped
                    .paint(point(text_x, y), lh, TextAlign::Left, None, window, cx);
            });
        }
        let line_y = sn(window, bounds.origin.y + height) - t;
        fill_cells(window, bounds.origin.x, right, line_y, t, theme.border);
    }
}

/// Each laid-out row's pieces of the selections (`selection_shape`): what
/// every selection covers of each row, in x from the window's left (past the
/// wrap indent and the sideways scroll), joined into one outline per
/// selection over rows that touch.
fn selection_pieces(
    prepaint: &Prepaint,
    buffer_rows: &[(usize, usize)],
    text_x: Pixels,
    tm: &TextMetrics,
) -> Vec<Vec<selection_shape::Piece>> {
    let rows = &prepaint.rows;
    let mut out: Vec<Vec<selection_shape::Piece>> = vec![Vec::new(); rows.len()];
    let (Some(first), Some(last)) = (buffer_rows.first(), buffer_rows.last()) else {
        return out;
    };
    // Display rows next to each other: nothing laid between them.
    let joins: Vec<bool> = (0..rows.len())
        .map(|i| i > 0 && rows[i].display == rows[i - 1].display + 1)
        .collect();
    // Vim's visual block: its selections, one a row, as one shape, so the
    // block's rows meet without rounded corners between them.
    #[allow(clippy::type_complexity)] // a local, named by the comment above
    let mut block: Option<(Vec<Option<selection_shape::Span>>, (bool, bool))> = None;
    for (sel, _) in &prepaint.selections {
        let range = sel.range();
        if range.is_empty() {
            continue;
        }
        let spans: Vec<Option<selection_shape::Span>> = rows
            .iter()
            .zip(buffer_rows)
            .map(|(laid, &(line_start, line_end))| {
                let row = inlay::selection_on_row(&range, &(line_start..line_end), laid.continues)?;
                let bytes = laid.line.selected_bytes(&row);
                let x0 = laid.shaped.x_for_index(bytes.start);
                let mut x1 = laid.shaped.x_for_index(bytes.end);
                if row.after && laid.folded.is_none() {
                    // The selection runs past the line break: one character
                    // cell more, or a short stub on an empty row.
                    x1 += if line_end == line_start {
                        px(tm.selection_empty_line_width)
                    } else {
                        prepaint.space_width
                    };
                }
                let row_x = text_x + px(laid.wrap_x);
                // A selection that comes over the wrap fills the row from
                // the text's left: its wrap indent and start mark too.
                let lead = wrap_marks::selection_lead(
                    laid.continuation,
                    range.start < line_start,
                    laid.wrap_x,
                );
                (x1 > x0).then(|| selection_shape::Span {
                    left: f32::from(row_x + x0) - lead,
                    right: f32::from(row_x + x1),
                })
            })
            .collect();
        // The selection goes on past the rows laid out.
        let open = (range.start < first.0, range.end > last.1);
        if prepaint.block_selection {
            let (all, all_open) =
                block.get_or_insert_with(|| (vec![None; rows.len()], (false, false)));
            for (slot, span) in all.iter_mut().zip(spans) {
                *slot = slot.or(span);
            }
            all_open.0 |= open.0;
            all_open.1 |= open.1;
            continue;
        }
        let pieces =
            selection_shape::pieces(&spans, &joins, open, tm.selection_radius, tm.line_height);
        for (ix, piece) in pieces.into_iter().enumerate() {
            out[ix].extend(piece);
        }
    }
    if let Some((spans, open)) = block {
        let pieces =
            selection_shape::pieces(&spans, &joins, open, tm.selection_radius, tm.line_height);
        for (ix, piece) in pieces.into_iter().enumerate() {
            out[ix].extend(piece);
        }
    }
    out
}

/// The dashes of a dashed guide inside one row's band, as (top, height) from
/// the row's top: `dash` on and `gap` off, counted from the block's top
/// `from_top` above the row, a dash cut where the band ends.
fn guide_dashes(from_top: Pixels, row: Pixels, dash: Pixels, gap: Pixels) -> Vec<(Pixels, Pixels)> {
    let period = dash + gap;
    if period <= px(0.) {
        return vec![(px(0.), row)];
    }
    let mut out = Vec::new();
    // The dash the row's top falls in or after.
    let mut at = px((from_top / period).floor() * f32::from(period)) - from_top;
    while at < row {
        let top = at.max(px(0.));
        let bottom = (at + dash).min(row);
        if bottom > top {
            out.push((top, bottom - top));
        }
        at += period;
    }
    out
}

pub(crate) fn paint_selection_piece(
    piece: &selection_shape::Piece,
    y: Pixels,
    lh: Pixels,
    color: Hsla,
    window: &mut Window,
) {
    let p = |(x, y): (f32, f32)| point(px(x), px(y));
    // Rows meet on a whole device pixel: an edge between two pixel rows is
    // antialiased in both pieces and leaves a thin line between them (seen
    // where the line height is not a whole number of device pixels).
    let top = crate::skin::snap(window, f32::from(y));
    let bottom = crate::skin::snap(window, f32::from(y + lh));
    let (start, steps) = selection_shape::outline(piece, top, bottom);
    let mut path = gpui::PathBuilder::fill();
    path.move_to(p(start));
    let mut at = start;
    for step in steps {
        match step {
            selection_shape::Step::Line { to } => {
                path.line_to(p(to));
                at = to;
            }
            selection_shape::Step::Arc { corner, to } => {
                let (a, b) = selection_shape::arc_controls(at, corner, to);
                path.cubic_bezier_to(p(to), p(a), p(b));
                at = to;
            }
        }
    }
    path.close();
    if let Ok(path) = path.build() {
        window.paint_path(path, color);
    }
}

/// How far a laid row's drawing reaches from its text's left: its text, and
/// on a folded head the mark and the block's tail after it.
fn laid_text_width(laid: &LaidOutRow, space_width: Pixels, tm: &TextMetrics) -> Pixels {
    match &laid.folded {
        Some(f) => {
            laid.shaped.x_for_index(f.at) + space_width * tm.folded_mark_cells + f.tail.width
        }
        None => laid.shaped.width,
    }
}

/// Whether a caret is on this display row of its line (the row's own
/// segment of a soft-wrapped line; a line's only row when it has a caret).
fn caret_on_display_row(prepaint: &Prepaint, laid: &LaidOutRow) -> bool {
    prepaint.selections.iter().any(|(_, p)| {
        p.row == laid.row
            && (laid.cols.contains(&p.column)
                || (p.column == laid.cols.end && !next_segment_owns(prepaint, laid, p.column)))
    })
}

/// A caret at the boundary between two wrapped segments belongs to the
/// later one (the start of the next display row), as Fleet shows it.
fn next_segment_owns(prepaint: &Prepaint, laid: &LaidOutRow, column: usize) -> bool {
    prepaint
        .rows
        .iter()
        .any(|r| r.row == laid.row && r.continuation && r.cols.start == column)
}

/// What Enter does beyond the brackets in a file of `language`, by its
/// own rule (`weep_syntax::indent`: the Python pack's `:` opening a body
/// and `return` closing one); every other language keeps the line's
/// indentation.
fn line_step(language: Option<Language>) -> impl Fn(&str) -> weep_text::LineStep {
    move |line| match language.map(|l| weep_syntax::indent::after_line(l, line)) {
        Some(weep_syntax::indent::Step::Deeper) => weep_text::LineStep::Deeper,
        Some(weep_syntax::indent::Step::Shallower) => weep_text::LineStep::Shallower,
        Some(weep_syntax::indent::Step::Under {
            columns,
            deeper,
            text,
        }) => weep_text::LineStep::Under {
            columns,
            deeper,
            text,
        },
        _ => weep_text::LineStep::Same,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_status_badge_sits_in_the_middle_of_the_first_line() {
        assert_eq!(file_status_top(20., 22.), 1.);
        assert_eq!(file_status_top(20., 30.), 5.);
        // A line lower than the box: at the top.
        assert_eq!(file_status_top(20., 16.), 0.);
    }

    #[test]
    fn the_status_badge_margin_leaves_the_top_on_a_tall_line() {
        // Within the margin of the top: from the top, as ever.
        assert_eq!(file_status_margin(1., 6.), (0., 1.));
        assert_eq!(file_status_margin(6., 6.), (0., 6.));
        // A zoomed line of 64: the box 22 down, the margin 6 above it.
        assert_eq!(file_status_margin(22., 6.), (16., 6.));
    }

    #[test]
    fn the_view_scrolls_sideways_only_as_far_as_the_caret_needs() {
        // In view with its margins: nothing moves.
        assert_eq!(scroll_x_to_show(0., 100., 400., 30.), 0.);
        assert_eq!(scroll_x_to_show(50., 200., 400., 30.), 50.);
        // Typed past the right edge: the caret keeps the margin there.
        assert_eq!(scroll_x_to_show(0., 390., 400., 30.), 20.);
        assert_eq!(scroll_x_to_show(0., 1000., 400., 30.), 630.);
        // Back to the left: the margin on that side, the line's start at most.
        assert_eq!(scroll_x_to_show(630., 500., 400., 30.), 470.);
        assert_eq!(scroll_x_to_show(630., 10., 400., 30.), 0.);
        assert_eq!(scroll_x_to_show(630., 200., 400., 30.), 0.);
        // A view narrower than its margins still shows the caret.
        assert_eq!(scroll_x_to_show(0., 100., 40., 30.), 70.);
        assert_eq!(scroll_x_to_show(0., 100., 0., 30.), 0.);
    }

    #[test]
    fn a_sql_statement_has_a_run_icon_on_its_first_line() {
        let text =
            "-- report\nselect 1;\n\nselect *\nfrom t; select 2;\n  \ninsert into t values (1)";
        let rows = statement_rows(text, &weep_db::Driver::Sqlite);
        // Each statement's first line, one starting where the last ends
        // included.
        assert_eq!(rows, [(1, 0), (3, 1), (4, 2), (6, 3)]);
        // Two starting on one line give one icon, the first's.
        let text = "select 1; select 2;\nselect 3";
        let rows = statement_rows(text, &weep_db::Driver::Sqlite);
        assert_eq!(rows, [(0, 0), (1, 2)]);
        assert!(statement_rows("  \n-- nothing\n", &weep_db::Driver::Sqlite).is_empty());
    }

    #[test]
    fn markdown_wraps_whatever_the_setting_says() {
        let off = Settings::default();
        assert!(!off.editor_soft_wrap_enabled());
        assert!(ViewOptions::for_file(&off, Some(Language::Markdown)).soft_wrap);
        assert!(!ViewOptions::for_file(&off, Some(Language::Rust)).soft_wrap);
        assert!(!ViewOptions::for_file(&off, None).soft_wrap);
        assert!(!always_wraps(Some(Language::Toml)) && !always_wraps(Some(Language::Json)));
    }

    #[test]
    fn wrap_breaks_like_fleet() {
        // The fixture's wide.txt line: `col001 col002 … col043`.
        let line: String = (1..=43)
            .map(|n| format!("col{n:03}"))
            .collect::<Vec<_>>()
            .join(" ");
        // Fleet at 104 columns: the first row ends with col015 exactly, the
        // second starts at the space before col016 and keeps its trailing
        // space, the third starts at col030.
        assert_eq!(wrap_points(&line, 4, 104, &[], 0, &[]), vec![0, 104, 203]);
        // A word longer than the row breaks hard; blanks after a full row of
        // text start the next one.
        assert_eq!(wrap_points("abcdefghij", 4, 4, &[], 0, &[]), vec![0, 4, 8]);
        assert_eq!(wrap_points("abcd  ef", 4, 4, &[], 0, &[]), vec![0, 4]);
    }

    #[test]
    fn the_text_at_the_top_stays_there_when_the_wrap_width_changes() {
        let line = "aaaa bbbb cccc dddd eeee ffff";
        let buffer = Buffer::new(&[line; 6].join("\n"));
        let mut map = DisplayMap {
            lh: 20.,
            lens_h: 20.,
            ..Default::default()
        };
        map.rebuild(&buffer, Some(40));
        // Row 3 at the top, 5 px scrolled into it.
        let y = map.top(map.display_row(3, 0)) + px(5.);
        let anchor = map.top_anchor(y);
        assert_eq!((anchor.row, anchor.column), (3, 0));
        // Narrower: the rows above wrap into more, row 3 is still on top.
        map.rebuild(&buffer, Some(10));
        let narrow = map.scroll_to_anchor(&anchor);
        assert!(narrow > y);
        assert_eq!(map.at(map.row_at(narrow)), (3, 0));
        assert_eq!(narrow - map.top(map.row_at(narrow)), px(5.));
        // And back: where it was.
        let anchor = map.top_anchor(narrow);
        map.rebuild(&buffer, Some(40));
        assert_eq!(map.scroll_to_anchor(&anchor), y);
        // A continuation row at the top keeps its text there too.
        map.rebuild(&buffer, Some(10));
        let second = map.top(map.display_row(3, 0) + 1);
        let anchor = map.top_anchor(second);
        assert_eq!((anchor.row, anchor.column), (3, 10));
        map.rebuild(&buffer, Some(15));
        let at = map.scroll_to_anchor(&anchor);
        assert_eq!(map.row_at(at), map.display_row(3, 10));
    }

    #[test]
    fn interline_blocks_take_display_rows_after_their_row() {
        let buffer = Buffer::new("a\nb\nc");
        let mut map = DisplayMap {
            blocks: vec![(0, 3)],
            ..Default::default()
        };
        map.rebuild(&buffer, None);
        assert!(!map.is_identity());
        assert_eq!(map.total, 6);
        assert_eq!(map.block_start(0), Some(1));
        assert_eq!(map.block_start(1), None);
        assert_eq!(map.display_row(1, 0), 4);
        assert_eq!(map.display_row(2, 0), 5);
        assert!(!map.is_gap(0));
        assert!((1..=3).all(|d| map.is_gap(d)));
        assert!(!map.is_gap(4));
        // A block row belongs to the row above it; text resumes after it.
        assert_eq!(map.at(2), (0, 0));
        assert_eq!(map.at(4), (1, 0));
    }

    #[test]
    fn vim_mode_hides_the_row_after_a_final_line_break() {
        // Vim (and Neovim) show "a\nb\n" as two lines: the empty row after
        // the final line break is no row, so it is neither drawn nor reached.
        let buffer = Buffer::new("a\nb\n");
        let mut map = DisplayMap {
            vim_rows: true,
            ..Default::default()
        };
        map.rebuild(&buffer, None);
        assert!(!map.is_identity());
        assert_eq!(map.total, 2);
        assert!(map.is_hidden(2) && !map.is_hidden(1));
        assert_eq!(map.at(5), (1, 0));
        // Down from the last row goes to its end, not onto the hidden row.
        assert_eq!(map.move_rows(&buffer, 0, None, 1).0, 2);
        assert_eq!(map.move_rows(&buffer, 2, None, 1).0, 3);
        // Text without a final line break, and an empty text, keep each row.
        for text in ["a\nb", "", "\n"] {
            let buffer = Buffer::new(text);
            map.rebuild(&buffer, None);
            let rows = weep_vim::motion::last_row(&buffer) + 1;
            assert_eq!(map.total, rows, "{text:?}");
        }
        // Without vim mode the row is there, as in Fleet.
        let buffer = Buffer::new("a\nb\n");
        let mut map = DisplayMap::default();
        map.rebuild(&buffer, None);
        assert_eq!(map.total, 3);
        assert_eq!(map.move_rows(&buffer, 2, None, 1).0, 4);
    }

    #[test]
    fn a_tags_name_is_underlined_its_brackets_not() {
        // The keys HTML's spans carry, from the highlighter itself.
        let html = "<p align=\"x\"><my-el></my-el></p>";
        let spans =
            weep_syntax::Highlighter::new().highlight(weep_syntax::Language::Html, html.as_bytes());
        let named: Vec<&str> = spans
            .iter()
            .filter(|s| is_tag_key(s.attribute))
            .map(|s| &html[s.range.clone()])
            .collect();
        assert_eq!(named, ["p", "my-el", "my-el", "p"]);
    }

    #[test]
    fn a_wrapped_rows_pieces_keep_its_indent() {
        assert_eq!(wrap_indent_cols("    <img alt>", 4, 40), 4);
        assert_eq!(wrap_indent_cols("\t\tx", 4, 40), 8);
        assert_eq!(wrap_indent_cols("no indent", 4, 40), 0);
        // Never more than half the width.
        assert_eq!(wrap_indent_cols("                x", 4, 20), 10);
        // A continuation holds its indent less: 10 columns, 4 of them
        // indent, so six chars a piece after the first.
        assert_eq!(
            wrap_points("    abcdefghijklmnopqr", 4, 10, &[], 4, &[]),
            vec![0, 10, 16]
        );
        let buffer = Buffer::new("    aaaa bbbb cccc dddd\nxx");
        let mut map = DisplayMap::default();
        map.rebuild(&buffer, Some(12));
        assert_eq!((map.wrap_indent(0), map.wrap_indent(1)), (4, 0));
        assert!(map.rows[0].segments.len() > 1);
        // The same rows again keep it with their wraps.
        map.rebuild(&buffer, Some(12));
        assert_eq!(map.wrap_indent(0), 4);
    }

    #[test]
    fn a_tables_rows_stay_whole_under_soft_wrap() {
        // Rows 1 and 2 are a table's: left whole at 10 columns while the
        // prose round them wraps, and the widest says how far to scroll.
        let buffer = Buffer::new("aaaa bbbb cccc\n| one | two three |\n| - | - |\ndddd eeee ffff");
        let mut map = DisplayMap {
            no_wrap: vec![1, 2],
            ..Default::default()
        };
        map.rebuild(&buffer, Some(10));
        let pieces: Vec<usize> = map.rows.iter().map(|r| r.segments.len()).collect();
        assert_eq!(pieces, [2, 1, 1, 2]);
        assert_eq!(map.wide_cols, 19);
        // The table gone: its rows wrap again, nothing is wide.
        map.no_wrap.clear();
        map.rebuild(&buffer, Some(10));
        let pieces: Vec<usize> = map.rows.iter().map(|r| r.segments.len()).collect();
        assert_eq!(pieces, [2, 3, 1, 2]);
        assert_eq!(map.wide_cols, 0);
    }

    #[test]
    fn code_vision_rows_sit_above_their_row_and_are_short() {
        // Fleet's 22 px lines with an 18.5 px code vision row above rows 0
        // and 2 (the second under an interline block after row 1).
        let buffer = Buffer::new("a\nb\nc\nd");
        let mut map = DisplayMap {
            lenses: vec![0, 2],
            blocks: vec![(1, 2)],
            lh: 22.,
            lens_h: 18.5,
            ..Default::default()
        };
        map.rebuild(&buffer, None);
        assert!(!map.is_identity());
        // 0: lens, 1: a, 2: b, 3-4: block, 5: lens, 6: c, 7: d.
        assert_eq!(map.total, 8);
        assert_eq!(map.lens_rows, vec![0, 5]);
        assert_eq!(map.display_row(0, 0), 1);
        assert_eq!(map.display_row(2, 0), 6);
        assert_eq!(map.lens_at(0), Some(0));
        assert_eq!(map.lens_at(5), Some(2));
        assert_eq!(map.lens_at(1), None);
        assert_eq!(map.lens_row(2), Some(5));
        assert_eq!(map.lens_row(1), None);
        assert!(map.is_gap(0) && map.is_gap(3) && map.is_gap(5));
        assert!(!map.is_gap(1) && !map.is_gap(6));
        // A code vision row above the first line belongs to no line before it.
        assert_eq!(map.at(0), (0, 0));
        // Places: the short rows shift what follows them.
        assert_eq!(map.top(0), px(0.));
        assert_eq!(map.top(1), px(18.5));
        assert_eq!(map.top(5), px(18.5 + 4. * 22.));
        assert_eq!(map.top(6), px(2. * 18.5 + 4. * 22.));
        assert_eq!(map.height(5), px(18.5));
        assert_eq!(map.height(6), px(22.));
        for d in 0..12 {
            let top = map.top(d);
            assert_eq!(map.row_at(top), d, "the top of {d}");
            assert_eq!(
                map.row_at(top + map.height(d) - px(0.25)),
                d,
                "the bottom of {d}"
            );
        }
        // Past the end the rows go on at the text's height (the overscroll).
        assert_eq!(map.top(9) - map.top(8), px(22.));
    }

    #[test]
    fn the_caret_glides_and_arrives() {
        let t0 = std::time::Instant::now();
        let ms = |n: u64| t0 + std::time::Duration::from_millis(n);
        // The first place: no glide.
        let (g, shown) = glide_step(None, (10., 0.), t0);
        assert_eq!(shown, (10., 0.));
        // A move starts from where the caret shows.
        let (g, shown) = glide_step(g, (110., 22.), ms(5));
        assert_eq!(shown, (10., 0.));
        // Half the time is well over half the way (ease out).
        let (g, shown) = glide_step(g, (110., 22.), ms(35));
        assert!(shown.0 > 80. && shown.0 < 110.);
        // At the end it is home.
        let (g, shown) = glide_step(g, (110., 22.), ms(70));
        assert_eq!(shown, (110., 22.));
        // A new target mid-way starts from the place it shows.
        let (g, _) = glide_step(g, (0., 0.), ms(80));
        let (_, shown) = glide_step(g, (0., 0.), ms(80));
        assert_eq!(shown, (110., 22.));
        assert_eq!(ease_out(0.), 0.);
        assert_eq!(ease_out(1.), 1.);
    }

    #[test]
    fn a_page_is_the_views_rows_a_part_row_counted() {
        assert_eq!(page_rows(696., 22.), 32);
        assert_eq!(page_rows(660., 22.), 30);
        assert_eq!(page_rows(10., 22.), 1);
        assert_eq!(page_rows(100., 0.), 1);
    }

    #[test]
    fn preview_jumps_keep_room_below_the_target_and_headers_above_it() {
        let line = px(28.);
        for (height, top) in [(115., 30.), (185., 56.), (246., 80.), (259., 85.)] {
            let offset = jump_offset(px(height), line, true);
            assert!((offset - px(top)).abs() < px(1.));
            let pinned = preview_headers(offset, line, 5);
            assert!(line * pinned as f32 <= offset);
        }
        assert_eq!(preview_headers(px(10.), line, 3), 0);
        assert_eq!(preview_headers(px(-8.), line, 3), 0);
        assert_eq!(preview_headers(px(-28.), line, 3), 3);
        assert_eq!(preview_headers(px(98.), line, 1), 1);
        assert_eq!(jump_offset(px(246.), line, false), px(109.));
    }

    #[test]
    fn line_wash_and_breakpoint_sit_where_fleet_draws_them() {
        // Batch 13 at 2x: the editor island from 376, the stopped line's and
        // the current line's wash from 382 to the island's right, its left
        // end rounded 4; the breakpoint 11.2 across, its centre at 403.
        let tm = TextMetrics::fleet(&Metrics::at(1.), 13., 22.);
        let (wash, corners) = line_wash(px(376.), px(904.), px(187.), px(22.), &tm);
        assert_eq!(wash.origin, point(px(382.), px(187.)));
        assert_eq!(wash.right(), px(904.));
        assert_eq!(wash.size.height, px(22.));
        assert_eq!((corners.top_left, corners.bottom_left), (px(4.), px(4.)));
        assert_eq!((corners.top_right, corners.bottom_right), (px(0.), px(0.)));
        let (left, width) = breakpoint_spot(&tm);
        assert!((f32::from(left + width / 2.) - 26.9).abs() < 0.01);
        assert_eq!(tm.breakpoint_hint_size, 11.2);
        // At zoom 2 everything doubles.
        let tm2 = TextMetrics::fleet(&Metrics::at(2.), 26., 44.);
        let (wash, _) = line_wash(px(0.), px(100.), px(0.), px(44.), &tm2);
        assert_eq!(wash.origin.x, px(12.));
    }

    #[test]
    fn fleet_gutter_holds_the_line_count() {
        // The eighteenth pass: numbers' right edge and text start from the
        // island's edge, for a font size's advance and a digit count.
        let at = |size: f32, digits: usize| {
            let tm = TextMetrics::fleet(&Metrics::at(1.), size, 22.);
            let tm = tm.with_number_column(digits, size * 0.6);
            (tm.gutter_number_right, tm.gutter_width, tm.fold_chevron_x)
        };
        assert_eq!(at(13., 3), (36., 62., 40.));
        assert_eq!(at(10., 4), (36., 62., 40.));
        let close = |(a, b, c): (f32, f32, f32), (x, y, z): (f32, f32, f32)| {
            assert!((a - x).abs() < 0.01 && (b - y).abs() < 0.01 && (c - z).abs() < 0.01);
        };
        close(at(13., 4), (43.2, 69.2, 47.2));
        close(at(16., 3), (40.8, 66.8, 44.8));
        close(at(16., 4), (50.4, 76.4, 54.4));
        close(at(20., 3), (48., 74., 52.));
        close(at(24., 4), (69.6, 95.6, 73.6));
    }

    #[test]
    fn tui_gutter_digits() {
        assert_eq!(gutter_digits(0, true), 3);
        assert_eq!(gutter_digits(99, true), 3);
        assert_eq!(gutter_digits(999, true), 3);
        assert_eq!(gutter_digits(1000, true), 4);
        assert_eq!(gutter_digits(123_456, true), 6);
        assert_eq!(gutter_digits(5000, false), 0);
    }

    #[test]
    fn snapping_lands_on_whole_steps() {
        assert_eq!(snap_to(0., 20.), 0.);
        assert_eq!(snap_to(29., 20.), 20.);
        assert_eq!(snap_to(31., 20.), 40.);
        assert_eq!(snap_to(7., 0.), 7.);
    }

    #[test]
    fn wheel_deltas_gather_into_rows() {
        // A trackpad's small deltas make a row once they add up to one.
        let (steps, rest) = whole_steps(px(0.), px(8.), 20.);
        assert_eq!((steps, rest), (0., px(8.)));
        let (steps, rest) = whole_steps(rest, px(15.), 20.);
        assert_eq!((steps, rest), (1., px(3.)));
        // Backwards drops what was gathered the other way.
        let (steps, rest) = whole_steps(px(15.), px(-45.), 20.);
        assert_eq!((steps, rest), (-2., px(-5.)));
        // A mouse wheel's lines are whole rows already.
        assert_eq!(whole_steps(px(0.), px(-60.), 20.), (-3., px(0.)));
    }

    /// A rewrap after edits keeps the wraps of the rows they left and
    /// makes the same map a wrap of every row does: random typing,
    /// deleting, line breaks, several carets, undo and redo, a replaced
    /// text, with a fold closed.
    #[test]
    fn a_rewrap_after_edits_equals_a_whole_wrap() {
        let mut seed: u64 = 0x0a11_ce55_7a11_0001;
        let mut next = move |n: usize| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed % n.max(1) as u64) as usize
        };
        let words = [
            "a ",
            "bb ",
            "ccc",
            "\n",
            "\t",
            "é ",
            "longwordwithoutbreak",
            "  ",
        ];
        let mut text = String::new();
        for i in 0..400 {
            text.push_str(words[i * 7 % words.len()]);
        }
        let mut buffer = Buffer::new(&text);
        let mut cursor = Cursor::new(&buffer);
        let mut map = DisplayMap::default();
        map.folds.push(Folded {
            start_row: 3,
            end_row: 5,
            inner: buffer.line_to_char(3) + 1..buffer.line_to_char(5),
        });
        map.rebuild(&buffer, Some(12));
        let segments = |m: &DisplayMap| -> Vec<(usize, Vec<usize>)> {
            m.rows
                .iter()
                .map(|r| (r.display_start, r.segments.clone()))
                .collect()
        };
        for step in 0..300 {
            let len = buffer.len_chars();
            match next(8) {
                0 => cursor.undo(&mut buffer),
                1 => cursor.redo(&mut buffer),
                2 => {
                    cursor.set_cursor(&buffer, next(len + 1));
                    cursor.add_caret_at(&buffer, next(len + 1));
                    cursor.insert(&mut buffer, words[next(words.len())]);
                }
                3 => {
                    cursor.set_cursor(&buffer, next(len + 1));
                    cursor.backspace(&mut buffer);
                }
                4 => {
                    let mut t = buffer.text();
                    t.push_str(" tail words here\n");
                    buffer.set_text(&t);
                }
                _ => {
                    cursor.set_cursor(&buffer, next(len + 1));
                    cursor.insert(&mut buffer, words[next(words.len())]);
                }
            }
            map.move_folds(&buffer);
            map.rebuild(&buffer, Some(12));
            let mut whole = DisplayMap {
                folds: map.folds.clone(),
                ..DisplayMap::default()
            };
            whole.rebuild(&buffer, Some(12));
            assert_eq!(segments(&map), segments(&whole), "step {step}");
            assert_eq!(map.total, whole.total, "step {step}");
        }
    }

    #[test]
    fn unchanged_rows_are_those_no_edit_touched() {
        let mut buffer = Buffer::new("a\nb\nc\nd\ne\n");
        let v = buffer.version();
        let mut cursor = Cursor::new(&buffer);
        cursor.set_cursor(&buffer, 4);
        cursor.insert(&mut buffer, "x\ny");
        let u = UnchangedRows::new(&buffer.edits_since(v).unwrap(), &buffer, 6).unwrap();
        // Rows 0 and 1 stay, rows 2 and 3 are the edit's, row 4 was row 3.
        assert_eq!((u.first, u.last, u.shift), (2, 3, 1));
        assert_eq!(
            (0..6).map(|r| u.old_row(r)).collect::<Vec<_>>(),
            [Some(0), Some(1), None, None, Some(3), Some(4)]
        );
    }

    #[test]
    fn deletions_mark_the_row_above() {
        let deletion = |row| weep_git::Hunk {
            row,
            rows: 0,
            kind: weep_git::HunkKind::Deleted,
            old: vec!["gone".into()],
        };
        assert!(tui_deletion_on(&deletion(5), 4));
        assert!(!tui_deletion_on(&deletion(5), 5));
        assert!(tui_deletion_on(&deletion(0), 0));
    }

    /// What a view shows with `heads` folded: the foldable rows, the hidden
    /// ones, each closed fold's rows, text before the mark and tail, and the
    /// sticky rows for each first row.
    type Shown = (
        Vec<(usize, usize)>,
        Vec<usize>,
        Vec<(usize, usize, String, String)>,
        Vec<Vec<usize>>,
    );

    fn shown(doc: &mut Document, map: &mut DisplayMap) -> Shown {
        let folds = doc.folds().to_vec();
        let buffer = &doc.buffer;
        let count = buffer.line_count();
        map.move_folds(buffer);
        map.rebuild(buffer, None);
        let closed = map.folds.iter().map(|f| {
            // A line's text keeps the character that ends it, but not an LF.
            let line = |row| {
                let ends = ['\r', '\u{b}', '\u{c}', '\u{85}', '\u{2028}', '\u{2029}'];
                buffer.line(row).trim_end_matches(ends).to_string()
            };
            let (head, tail) = (line(f.start_row), line(f.end_row));
            let at = f.inner.start - buffer.line_to_char(f.start_row);
            let rest = f.inner.end - buffer.line_to_char(f.end_row);
            (
                f.start_row,
                f.end_row,
                head.chars().take(at).collect(),
                tail.chars().skip(rest).collect(),
            )
        });
        (
            folds.iter().map(|f| (f.start_row, f.end_row)).collect(),
            (0..count).filter(|r| map.is_hidden(*r)).collect(),
            closed.collect(),
            (0..count).map(|r| enclosing_heads(&folds, r)).collect(),
        )
    }

    fn fold_heads(doc: &mut Document, map: &mut DisplayMap, heads: &[usize]) {
        for row in heads {
            let folds = doc.folds().to_vec();
            let fold = folds
                .iter()
                .filter(|f| f.start_row == *row)
                .max_by_key(|f| f.end_row);
            let fold = fold.unwrap_or_else(|| panic!("no fold on {row}"));
            map.folds.push(Folded::from_fold(fold, &doc.buffer));
        }
        map.folds.sort_by_key(|f| f.start_row);
    }

    fn rust_document(text: &str) -> Document {
        let settings = Settings::parse("{}").unwrap();
        let path = std::path::PathBuf::from("/nowhere/w2.rs");
        Document::new(Some(path), text, &settings)
    }

    #[test]
    fn a_fold_sits_on_the_rows_the_editor_shows() {
        let mut doc = rust_document("a\u{c}fn f() {\n x\n}\n");
        let mut map = DisplayMap::default();
        fold_heads(&mut doc, &mut map, &[1]);
        let (folds, hidden, closed, _) = shown(&mut doc, &mut map);
        assert_eq!(folds, vec![(1, 3)]);
        assert_eq!(hidden, vec![2, 3], "as in the control");
        assert_eq!(closed, vec![(1, 3, "fn f() {".into(), "}".into())]);
    }

    #[test]
    fn guide_dashes_keep_their_place_from_the_block_top() {
        let d = |from: f32| {
            guide_dashes(px(from), px(22.), px(5.), px(3.))
                .into_iter()
                .map(|(t, h)| (f32::from(t), f32::from(h)))
                .collect::<Vec<_>>()
        };
        // The block's first row: dashes at 0, 8, 16, the last cut at 22.
        assert_eq!(d(0.), vec![(0., 5.), (8., 5.), (16., 5.)]);
        // Its second row starts 22 down: 6 into the third period's gap
        // (16..21 on, 21..24 off), so 2 off, then dashes at 2, 10, 18.
        assert_eq!(d(22.), vec![(2., 5.), (10., 5.), (18., 4.)]);
        // A row starting inside a dash shows its rest.
        assert_eq!(d(3.), vec![(0., 2.), (5., 5.), (13., 5.), (21., 1.)]);
    }

    #[test]
    fn folds_are_those_of_the_same_rows_ended_by_lfs() {
        // Each `^` is the character; the control has an LF there.
        let shapes: [(&str, &[&[usize]]); 6] = [
            ("a^fn f() {| x|}|", &[&[1]]),
            ("^^fn f() {| x|}^fn g() {| y|}^z|", &[&[2], &[5], &[2, 5]]),
            ("fn f() {| x^ y^|}^z|", &[&[0]]),
            (
                "^mod m {| fn f() {| \u{1F600}^|^ }| fn g() {| }|}|",
                &[&[1], &[2], &[1, 2]],
            ),
            (
                "/* a^ b| c */^fn f(| a: u8^|) {| x|}|",
                &[&[0], &[3], &[0, 3]],
            ),
            ("struct S {^ a: u8,| b: [u8;^ 2|],|}^", &[&[0]]),
        ];
        for c in ["\r", "\u{b}", "\u{c}", "\u{85}", "\u{2028}", "\u{2029}"] {
            for (shape, heads) in shapes {
                // One character with every choice, the rest with the last.
                let from = if c == "\u{c}" { 0 } else { heads.len() - 1 };
                for heads in &heads[from..] {
                    // A CRLF is an LF in the buffer.
                    let lf = if c == "\u{c}" { "\r\n" } else { "\n" };
                    let text = shape.replace('^', c).replace('|', lf);
                    // A CR and an LF together end one row.
                    if c == "\r" && shape.contains("^|") {
                        continue;
                    }
                    let mut special = rust_document(&text);
                    let mut control = rust_document(&shape.replace(['^', '|'], "\n"));
                    let mut maps = [DisplayMap::default(), DisplayMap::default()];
                    for (doc, map) in [&mut special, &mut control].into_iter().zip(&mut maps) {
                        fold_heads(doc, map, heads);
                    }
                    assert_eq!(special.buffer.line_count(), control.buffer.line_count());
                    // Nothing, before the folds, inside the last closed
                    // one (a break too), and all of it undone.
                    let inside = maps[1].folds.last().unwrap().inner.start + 2;
                    let edits = [
                        (0, ""),
                        (0, "q"),
                        (0, "q\n"),
                        (inside + 3, "w"),
                        (inside + 3, "\n"),
                    ];
                    let mut cursors = [Cursor::new(&special.buffer), Cursor::new(&control.buffer)];
                    for (at, new) in edits
                        .into_iter()
                        .map(|(a, n)| (a, Some(n)))
                        .chain([(0, None); 5])
                    {
                        let mut seen = Vec::new();
                        for ((doc, map), cursor) in [&mut special, &mut control]
                            .into_iter()
                            .zip(&mut maps)
                            .zip(&mut cursors)
                        {
                            match new {
                                Some("") => {}
                                Some(new) => {
                                    cursor.set_cursor(&doc.buffer, at);
                                    cursor.insert(&mut doc.buffer, new);
                                }
                                None => {
                                    cursor.undo(&mut doc.buffer);
                                }
                            }
                            seen.push(shown(doc, map));
                        }
                        assert_eq!(seen[0], seen[1], "{text:?} {heads:?} {new:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn a_fold_whose_opener_is_lines_below_its_start_stays_put() {
        // The tree's own rows: the node starts on the row above its bracket.
        let settings = Settings::parse("{}").unwrap();
        for (name, text) in [("w2.md", "t\n[]"), ("w2.toml", "[\n{}d")] {
            let path = std::path::PathBuf::from("/nowhere").join(name);
            let mut doc = Document::new(Some(path), text, &settings);
            let mut map = DisplayMap::default();
            fold_heads(&mut doc, &mut map, &[0]);
            let before = shown_rows(&mut doc, &mut map);
            assert_eq!(before, (vec![(0, 1)], vec![(0, 1)], vec![1]), "{text:?}");
            // Nothing is inside it, so an edit elsewhere unfolds it.
            let mut cursor = Cursor::new(&doc.buffer);
            cursor.set_cursor(&doc.buffer, 0);
            cursor.insert(&mut doc.buffer, " ");
            let (_, closed, hidden) = shown_rows(&mut doc, &mut map);
            assert_eq!((closed, hidden), (vec![], vec![]), "{text:?}");
        }
    }

    /// The foldable rows, the closed folds' and the hidden ones.
    #[allow(clippy::type_complexity)]
    fn shown_rows(
        doc: &mut Document,
        map: &mut DisplayMap,
    ) -> (Vec<(usize, usize)>, Vec<(usize, usize)>, Vec<usize>) {
        let rows = doc.folds().iter().map(|f| (f.start_row, f.end_row));
        let rows = rows.collect();
        map.move_folds(&doc.buffer);
        map.rebuild(&doc.buffer, None);
        (
            rows,
            map.folds.iter().map(|f| (f.start_row, f.end_row)).collect(),
            (0..doc.buffer.line_count())
                .filter(|r| map.is_hidden(*r))
                .collect(),
        )
    }

    #[test]
    fn a_fold_starts_on_the_row_its_hidden_text_does() {
        let settings = Settings::parse("{}").unwrap();
        for (name, text, folded) in [
            ("w2.md", "# T\u{c}x\nb\n", (1, 2, "x", "")),
            ("w2.toml", "[a]\u{b}\n] # c\nd = 1\n", (1, 3, "", "")),
        ] {
            let path = std::path::PathBuf::from("/nowhere").join(name);
            let mut doc = Document::new(Some(path), text, &settings);
            let mut map = DisplayMap::default();
            let folds = doc.folds().to_vec();
            assert_eq!(
                (folds[0].start_row, folds[0].end_row),
                (folded.0, folded.1),
                "{text:?}"
            );
            fold_heads(&mut doc, &mut map, &[folded.0]);
            let before = shown(&mut doc, &mut map);
            assert_eq!(before.1, (folded.0 + 1..=folded.1).collect::<Vec<_>>());
            assert_eq!(
                before.2,
                vec![(folded.0, folded.1, folded.2.into(), folded.3.into())]
            );
            // An edit elsewhere leaves a closed fold where it is.
            let mut cursor = Cursor::new(&doc.buffer);
            let end = doc.buffer.len_chars();
            cursor.set_cursor(&doc.buffer, end);
            cursor.insert(&mut doc.buffer, "q");
            let after = shown(&mut doc, &mut map);
            assert_eq!((after.1, after.2), (before.1, before.2), "{text:?}");
        }
    }
}
