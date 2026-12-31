//! Smart Mode in the editor view (M7): the completion popup with its
//! documentation pane, the parameter info popup and the documentation
//! popup, all fed by the workspace from the document's language server
//! (`workspace/smart.rs`) and painted over the editor element like the
//! problems widget. The view asks through [`EditorEvent`]s and the
//! workspace answers through the `show_*` methods here.
//!
//! Batch 12 has not run, so every size is an estimate (`theme.rs`,
//! `COMPLETION_*` and `SMART_POPUP_*`); the colours are Fleet's keys:
//! `listItem.*` for the rows, `completion.match.text` for the matched
//! chars, `parameterInfo.match.text` for the active parameter, `popup.*`
//! for the frames.

use super::*;
use crate::list::{self, Move};
use crate::theme::metrics::COMPLETION_MAX_ROWS;
use gpui::{AnyElement, Hsla};
use weep_lsp::lsp_types::{CompletionItem, CompletionItemKind, InsertTextFormat, SignatureHelp};
use weep_lsp::markup::Line;
use weep_lsp::TextChange;
use weep_search::fuzzy_match;

/// M10: the `data` of a completion item that is a snippet tabstop's choice.
const SNIPPET_CHOICE: &str = "weep/snippet-choice";
/// M10: the `data` of a completion item that is one of the file's snippets.
pub(super) const SNIPPET_DEF: &str = "weep/snippet";

/// One completion the server offered, with its edit already in WEEP's
/// char offsets (the workspace knows the server's position encoding).
#[derive(Clone, Debug)]
pub struct Candidate {
    pub item: CompletionItem,
    /// The server that offered it (the workspace's index; M11: a file may
    /// have several), which `completionItem/resolve` goes to. None for
    /// WEEP's own rows (snippets, a tabstop's choices, the crates lane's).
    pub server: Option<usize>,
    /// The chars the item replaces, at the version it was requested at.
    pub replace: Option<Range<usize>>,
    /// Its additional edits (an import to add), at the same version.
    pub additional: Vec<TextChange>,
}

#[derive(Clone, Debug)]
struct Filtered {
    ix: usize,
    score: i32,
    /// Matched char indices in the label, for the accent colour.
    positions: Vec<usize>,
}

#[derive(Default)]
pub struct CompletionPopup {
    /// Which popup this is (`SmartState::completion_serial`): an item's
    /// resolved documentation goes only to the popup it was asked for.
    serial: u64,
    candidates: Vec<Candidate>,
    /// Where the completed word starts, at `version`.
    start: usize,
    version: u64,
    is_incomplete: bool,
    filtered: Vec<Filtered>,
    selected: usize,
    scroll_top: usize,
    followed: Option<(usize, usize)>,
    /// The wheel's pixels not yet a whole row.
    wheel: f32,
    /// The tui skin's list scroll: whole rows, the wheel included (rule 6).
    tui_scroll: crate::skin::RowScroll,
    /// The resolved documentation of the selected item, and for which.
    docs: Option<Vec<Line>>,
    docs_for: Option<usize>,
    docs_shown: bool,
}

struct CompletionPage {
    y: Pixels,
    height: Pixels,
    rows: usize,
}

impl CompletionPopup {
    fn selected_item(&self) -> Option<&Candidate> {
        let row = self.filtered.get(self.selected)?;
        Some(&self.candidates[row.ix])
    }

    fn next_selection(&self, mv: Move) -> Option<usize> {
        let current = Some(self.selected);
        let len = self.filtered.len();
        let rows = self.followed.map_or(COMPLETION_MAX_ROWS, |(_, rows)| rows);
        match mv {
            Move::Up | Move::Down => list::wrap(current, len, mv == Move::Down),
            _ => list::step(current, len, mv, rows),
        }
    }

    fn page(
        &mut self,
        anchor: Bounds<Pixels>,
        pane: Pixels,
        m: &Metrics,
    ) -> Option<CompletionPage> {
        if anchor.bottom() <= px(0.) || anchor.top() >= pane {
            return None;
        }
        let total = self.filtered.len();
        let limit = total.min(COMPLETION_MAX_ROWS);
        let height_for = |rows| px(rows as f32 * m.completion_row + 2. * m.completion_pad);
        let gap = px(m.completion_gap_y);
        let above = anchor.top() - gap;
        let below = pane - anchor.bottom() - gap;
        let flip = below < height_for(limit) && above > below;
        let room = if flip { above } else { below };
        let rows = (1..=limit).rev().find(|&n| height_for(n) <= room)?;
        let height = height_for(rows);
        let y = if flip {
            above - height
        } else {
            anchor.bottom() + gap
        };
        let current = (self.selected, rows);
        let follow = self.followed.replace(current) != Some(current);
        self.scroll_top = completion_top(
            self.scroll_top,
            follow.then_some(self.selected),
            total,
            rows,
        );
        Some(CompletionPage { y, height, rows })
    }
}

pub struct SignaturePopup {
    help: SignatureHelp,
}

/// How long a documentation card with a link stays after the pointer left
/// its symbol, for the pointer to reach the card (an estimate).
pub(super) const HOVER_LINGER: Duration = Duration::from_millis(300);

pub struct HoverPopup {
    pub(super) lines: Vec<Line>,
    /// The char the popup sits over.
    anchor: usize,
    /// The symbol's range, when the server gave one: the pointer may rest
    /// anywhere in it without closing the popup.
    range: Option<Range<usize>>,
    pub(super) from_mouse: bool,
    /// How far the card was dragged from where it opened, and the size it
    /// was given by its edges (none: as wide and high as its text asks).
    moved: Point<Pixels>,
    size: Option<gpui::Size<Pixels>>,
    /// Its "⋮" menu is open: the card then stays.
    menu: bool,
}

/// What of the documentation card a press took hold of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum HoverGrip {
    Move,
    Right,
    Bottom,
    Corner,
}

/// A drag of the documentation card: the grip, where the press was, and
/// the card's offset and size then.
#[derive(Clone, Copy, Debug)]
pub(super) struct HoverDrag {
    grip: HoverGrip,
    from: Point<Pixels>,
    moved: Point<Pixels>,
    size: gpui::Size<Pixels>,
}

/// The card's offset and size after a drag by `(dx, dy)`: moved whole, or
/// an edge taken along, never under [`HOVER_MIN`].
pub(super) fn hover_dragged(
    grip: HoverGrip,
    moved: (f32, f32),
    size: (f32, f32),
    (dx, dy): (f32, f32),
) -> ((f32, f32), (f32, f32)) {
    let wide = (size.0 + dx).max(HOVER_MIN.0);
    let high = (size.1 + dy).max(HOVER_MIN.1);
    match grip {
        HoverGrip::Move => ((moved.0 + dx, moved.1 + dy), size),
        HoverGrip::Right => (moved, (wide, size.1)),
        HoverGrip::Bottom => (moved, (size.0, high)),
        HoverGrip::Corner => (moved, (wide, high)),
    }
}

/// The rows a card's text takes at `chars` to a row (an estimate, for
/// where the card is put before it is laid out): prose wrapped, code and
/// rules one each.
pub(super) fn hover_rows(lines: &[Line], chars: usize) -> usize {
    let chars = chars.max(1);
    lines
        .iter()
        .map(|l| match l.code || l.separator {
            true => 1,
            false => l.text.chars().count().div_ceil(chars).max(1),
        })
        .sum()
}

/// A place in a card's text: its line and the byte in it.
pub(super) type CardPlace = (usize, usize);

/// What of a line of `len` bytes, the card's line `line`, a selection
/// from `sel.0` to `sel.1` (either way round) covers.
pub(super) fn card_selected(
    line: usize,
    len: usize,
    sel: (CardPlace, CardPlace),
) -> Option<Range<usize>> {
    let (from, to) = if sel.0 <= sel.1 { sel } else { (sel.1, sel.0) };
    if from == to || line < from.0 || line > to.0 {
        return None;
    }
    let start = if line == from.0 { from.1.min(len) } else { 0 };
    let end = if line == to.0 { to.1.min(len) } else { len };
    (start < end || (line != to.0 && len == 0)).then_some(start..end.max(start))
}

/// The text a selection covers, a line break between the lines.
pub(super) fn card_selection_text(lines: &[Line], sel: (CardPlace, CardPlace)) -> String {
    let (from, to) = if sel.0 <= sel.1 { sel } else { (sel.1, sel.0) };
    let mut out: Vec<&str> = Vec::new();
    for (ix, line) in lines.iter().enumerate().take(to.0 + 1).skip(from.0) {
        let text = line.text.as_str();
        let cut = |at: usize| {
            (0..=at.min(text.len()))
                .rev()
                .find(|i| text.is_char_boundary(*i))
        };
        let start = if ix == from.0 {
            cut(from.1).unwrap_or(0)
        } else {
            0
        };
        let end = if ix == to.0 {
            cut(to.1).unwrap_or(0)
        } else {
            text.len()
        };
        out.push(&text[start.min(end)..end]);
    }
    out.join("\n")
}

/// A line's text as pieces drawn alike, in order, none overlapping: each
/// with whether it is inline code, the link it is, and whether it is
/// selected. Text that is none of these is left out.
pub(super) fn card_pieces(
    len: usize,
    runs: &[weep_lsp::markup::Run],
    selected: Option<Range<usize>>,
) -> Vec<(Range<usize>, bool, Option<usize>, bool)> {
    let mut cuts: Vec<usize> = vec![0, len];
    for r in runs {
        cuts.extend([r.range.start.min(len), r.range.end.min(len)]);
    }
    if let Some(s) = &selected {
        cuts.extend([s.start.min(len), s.end.min(len)]);
    }
    cuts.sort_unstable();
    cuts.dedup();
    cuts.windows(2)
        .filter_map(|w| {
            let run = runs
                .iter()
                .position(|r| r.range.start <= w[0] && w[1] <= r.range.end);
            let code = run.is_some_and(|r| runs[r].code);
            let link = run.filter(|r| runs[*r].link.is_some());
            let sel = selected
                .as_ref()
                .is_some_and(|s| s.start <= w[0] && w[1] <= s.end);
            (code || link.is_some() || sel).then_some((w[0]..w[1], code, link, sel))
        })
        .collect()
}

/// The card's text size after a step up or down: a tenth at a time,
/// between half and twice the interface's.
pub(super) fn card_zoom_step(zoom: f32, up: bool) -> f32 {
    let step = if up { 0.1 } else { -0.1 };
    (((zoom + step) * 10.).round() / 10.).clamp(0.5, 2.)
}

/// How many cards Back reaches.
const HOVER_HISTORY: usize = 20;

/// The smallest a card is dragged to, and the width of the bands along
/// its right and bottom edges that resize it (estimates).
const HOVER_MIN: (f32, f32) = (220., 96.);
const HOVER_BAND: f32 = 6.;

/// What the view keeps for Smart Mode.
#[derive(Default)]
pub struct SmartState {
    /// A server serves this document: the popups and the auto popup are on.
    pub on: bool,
    completion_triggers: Vec<char>,
    signature_triggers: Vec<char>,
    pub(super) completion: Option<CompletionPopup>,
    /// The count of completion popups opened, the last one's serial.
    completion_serial: u64,
    signature: Option<SignaturePopup>,
    pub(super) hover: Option<HoverPopup>,
    /// The quick fixes fetched for the expanded problem and (M10) the
    /// hovered one, with the actions behind them.
    fixes: ProblemFixes,
    pub(super) quick_fixes: Option<super::quick_fixes::QuickFixPopup>,
    pub(super) fix_serial: u64,
    /// The typo the quick fixes popup is about, when it lists spelling fixes.
    pub(super) spell_fix: Option<super::spell::SpellFix>,
    /// The hovered typo's range, word and suggestions, for its card.
    pub(super) typo_hover: Option<(std::ops::Range<usize>, String, Vec<String>)>,
    /// M10: where the expanded card's chevron was last laid out (window
    /// coordinates), for the popup it opens.
    pub(super) chevron: std::rc::Rc<std::cell::Cell<Option<Bounds<Pixels>>>>,
    /// `show-documentation` toggled the pane; it stays for later popups.
    docs_wanted: bool,
    pending_snippets: Option<gpui::Subscription>,
    auto_task: Option<Task<()>>,
    /// The char under the pointer, for the documentation on hover.
    pointer_offset: Option<usize>,
    pointer_epoch: u64,
    pointer_task: Option<Task<()>>,
    /// The pointer is on the documentation card itself, which then stays
    /// (a link in it can be clicked), and the wait a card with a link is
    /// given for the pointer to reach it ([`HOVER_LINGER`]).
    over_hover: bool,
    hover_close: Option<Task<()>>,
    /// The card being moved or resized, and where it was last laid out
    /// (window coordinates), for the size a resize starts from.
    pub(super) hover_drag: Option<HoverDrag>,
    hover_bounds: Rc<std::cell::Cell<Option<Bounds<Pixels>>>>,
    /// The card's lines as laid out in this frame, by line, for the place
    /// under the pointer; its selection (anchor, head) and whether the
    /// button is still down on it.
    hover_texts: Rc<std::cell::RefCell<Vec<(usize, gpui::TextLayout)>>>,
    pub(super) hover_select: Option<(CardPlace, CardPlace)>,
    pub(super) hover_selecting: bool,
    /// The cards shown, the oldest first, and the one showing: the
    /// menu's Back and Forward.
    hover_history: Vec<Vec<Line>>,
    hover_at: usize,
    /// Closes the completion and parameter info when the focus leaves the
    /// view (the sweep, live 19-24: the completion stayed drawn over the
    /// editor after the focus went to the terminal and the file reloaded).
    /// Made on the first frame, the first place a window is at hand.
    blur: Option<[gpui::Subscription; 2]>,
    /// The focus has left the view: an answer still on its way opens
    /// nothing (one asked for in a split opened there after the caret had
    /// gone to the other, beside that one's own).
    away: bool,
}

impl SmartState {
    fn cancel_auto_completion(&mut self) {
        self.auto_task = None;
        self.pending_snippets = None;
    }

    fn close_popups(&mut self) {
        self.cancel_auto_completion();
        self.completion = None;
        self.signature = None;
        self.pointer_task = None;
        self.pointer_offset = None;
        self.hover_close = None;
        self.hover = None;
        self.dismiss_quick_fixes();
    }

    fn still_hovering(&self, anchor: usize, range: Option<&Range<usize>>) -> bool {
        self.pointer_offset
            .is_some_and(|p| p == anchor || range.is_some_and(|r| r.contains(&p)))
    }

    pub(super) fn dismiss_quick_fixes(&mut self) -> bool {
        self.fix_serial += 1;
        self.quick_fixes.take().is_some()
    }

    fn sync_fixes(
        &mut self,
        problems: &[Problem],
        expanded: Option<usize>,
        hovered: Option<usize>,
    ) -> Vec<FixKey> {
        let mut wanted = Vec::new();
        if let Some(quick_fixes::FixSource::Problem(ix)) =
            self.quick_fixes.as_ref().map(|q| q.source)
        {
            match self.fixes.current(ix, problems) {
                Some(answer) => wanted.push(answer.key.clone()),
                None => self.quick_fixes = None,
            }
        }
        for index in [expanded, hovered].into_iter().flatten() {
            if wanted.iter().any(|key| key.index == index) {
                continue;
            }
            if let Some(key) = FixKey::of(problems, index) {
                wanted.push(key);
            }
        }
        self.fixes.want(wanted)
    }

    fn selected_completion(&self) -> Option<&Candidate> {
        self.completion.as_ref()?.selected_item()
    }

    fn clear_empty_completion(&mut self) {
        if self
            .completion
            .as_ref()
            .is_some_and(|p| p.filtered.is_empty() && !p.is_incomplete)
        {
            self.completion = None;
        }
    }

    /// A popup up that Escape closes (vim mode lets it have the named keys).
    pub(super) fn any_popup(&self) -> bool {
        self.selected_completion().is_some()
            || self.signature.is_some()
            || self.hover.is_some()
            || self.quick_fixes.is_some()
    }

    /// The fix titles fetched for problem `ix`, primary first.
    pub(super) fn fix_titles(&self, ix: usize) -> Option<&Vec<String>> {
        self.fixes.titles(ix)
    }
}

/// What says which problem a card's fixes belong to: its place in the list
/// with its range and words. After the problems change (a fix applied, an
/// edit, the server's next answer) the same index may hold another problem,
/// or the same one elsewhere, whose fixes must be asked for again.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FixKey {
    index: usize,
    range: Range<usize>,
    message: String,
}

impl FixKey {
    pub(super) fn of(problems: &[crate::document::Problem], index: usize) -> Option<FixKey> {
        problems.get(index).map(|p| FixKey {
            index,
            range: p.range.clone(),
            message: p.message.clone(),
        })
    }

    fn matches(&self, problems: &[Problem]) -> bool {
        problems
            .get(self.index)
            .is_some_and(|p| p.range == self.range && p.message == self.message)
    }

    /// The problem's chars, which its fixes are asked for.
    pub fn range(&self) -> Range<usize> {
        self.range.clone()
    }
}

/// A code action, with the server that offered it (M11: a file's servers
/// each offer their own; the workspace's index) and when it was asked for.
#[derive(Clone, Debug)]
pub struct Fix {
    pub server: usize,
    pub asked: weep_lsp::stale::Moment,
    pub action: weep_lsp::lsp_types::CodeActionOrCommand,
}

/// Which answer a problem's fix was taken from: a resolved action goes back
/// only into that answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FixStamp {
    key: FixKey,
    serial: u64,
}

/// The fixes of the problems whose cards show them. They are kept by the
/// problem they were asked for, not by its index: once the problems change
/// (a fix applied, an edit, a server's next answer) the index may name
/// another problem, and an answer, a preview or an apply for the old one
/// is dropped.
#[derive(Default)]
struct ProblemFixes {
    /// The problems asked for, answered or not.
    asked: Vec<FixKey>,
    answered: Vec<Answered>,
    /// The count of answers taken, the last one's serial.
    serial: u64,
}

struct Answered {
    key: FixKey,
    serial: u64,
    /// The rows' titles, the primary first.
    titles: Vec<String>,
    /// The server actions behind the titles, in their order; none when
    /// another lane keeps its own (the crates lane's).
    fixes: Vec<Fix>,
}

impl ProblemFixes {
    fn clear(&mut self) {
        self.asked.clear();
        self.answered.clear();
    }

    /// Keeps the problems still `wanted` and their answers; the ones to
    /// ask for, noted as asked.
    fn want(&mut self, wanted: Vec<FixKey>) -> Vec<FixKey> {
        self.asked.retain(|k| wanted.contains(k));
        self.answered.retain(|a| wanted.contains(&a.key));
        let new: Vec<FixKey> = wanted
            .into_iter()
            .filter(|k| !self.asked.contains(k))
            .collect();
        self.asked.extend(new.iter().cloned());
        new
    }

    /// An answer for `key`: taken when it was asked for and `problems`
    /// still have that problem at its index.
    fn answer(
        &mut self,
        key: FixKey,
        titles: Vec<String>,
        fixes: Vec<Fix>,
        problems: &[crate::document::Problem],
    ) -> bool {
        if !self.asked.contains(&key) || !key.matches(problems) {
            return false;
        }
        self.serial += 1;
        self.answered.retain(|a| a.key.index != key.index);
        self.answered.push(Answered {
            key,
            serial: self.serial,
            titles,
            fixes,
        });
        true
    }

    fn answer_at(&self, index: usize) -> Option<&Answered> {
        self.answered.iter().find(|a| a.key.index == index)
    }

    fn titles(&self, index: usize) -> Option<&Vec<String>> {
        Some(&self.answer_at(index)?.titles)
    }

    fn current(&self, index: usize, problems: &[Problem]) -> Option<&Answered> {
        self.answer_at(index).filter(|a| a.key.matches(problems))
    }

    fn selection(&self, problem: usize, fix: usize, problems: &[Problem]) -> Option<EditorEvent> {
        let answer = self.current(problem, problems)?;
        answer.titles.get(fix)?;
        if answer.fixes.is_empty() {
            return Some(EditorEvent::ApplyProblemFix { problem, fix });
        }
        Some(EditorEvent::ApplyQuickFix(Box::new(
            answer.fixes.get(fix)?.clone(),
        )))
    }

    /// Row `item` of problem `index`'s fixes, when `problems` still have
    /// the problem they were asked for there.
    fn fix(
        &self,
        index: usize,
        item: usize,
        problems: &[crate::document::Problem],
    ) -> Option<(FixStamp, Fix)> {
        let answered = self.current(index, problems)?;
        let stamp = FixStamp {
            key: answered.key.clone(),
            serial: answered.serial,
        };
        Some((stamp, answered.fixes.get(item)?.clone()))
    }

    /// A row resolved (`codeAction/resolve`) in place of the one taken
    /// with `stamp`, when that answer is still held.
    fn resolved(&mut self, stamp: &FixStamp, item: usize, fix: Fix) -> bool {
        let answered = self
            .answered
            .iter_mut()
            .find(|a| a.key == stamp.key && a.serial == stamp.serial);
        match answered.and_then(|a| a.fixes.get_mut(item)) {
            Some(slot) => {
                *slot = fix;
                true
            }
            None => false,
        }
    }
}

/// Whether resolved documentation for item `ix` of popup `serial` belongs
/// to the popup open now (`open`: its serial and its selected item).
fn docs_fit(open: Option<(u64, usize)>, serial: u64, ix: usize) -> bool {
    open == Some((serial, ix))
}

fn auto_snippet(doc: &Document, caret: usize) -> bool {
    let Some(at) = caret.checked_sub(1) else {
        return false;
    };
    doc.buffer.char_at(at).is_some_and(is_word)
        && doc
            .attribute_at(doc.buffer.char_to_byte(at))
            .is_none_or(crate::document::code_attribute)
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// The disc a completion row shows before its label: Fleet paints a
/// coloured circle with a letter for callables (an "m" for a method, an
/// "f" for a function, both red) and nothing for the rest (thirteenth pass).
fn kind_disc(kind: Option<CompletionItemKind>) -> Option<&'static str> {
    match kind {
        Some(CompletionItemKind::FUNCTION) | Some(CompletionItemKind::CONSTRUCTOR) => Some("f"),
        Some(CompletionItemKind::METHOD) => Some("m"),
        _ => None,
    }
}

/// The colour a colour item stands for, drawn as a swatch where the disc
/// goes (the web pack's step 7: Tailwind's `bg-red-500`, the CSS server's
/// `red`). Servers give it as the item's documentation, a `#rgb`,
/// `#rrggbb` or `#rrggbbaa` (VS Code's convention); anything else
/// (`transparent`, `currentColor`) has none.
fn colour_of(item: &CompletionItem) -> Option<weep_theme::Color> {
    use weep_lsp::lsp_types::Documentation;
    if item.kind != Some(CompletionItemKind::COLOR) {
        return None;
    }
    let text = match item.documentation.as_ref()? {
        Documentation::String(s) => s.as_str(),
        Documentation::MarkupContent(m) => m.value.as_str(),
    };
    let hex = text.trim().strip_prefix('#')?;
    if hex.len() == 3 && hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        let long: String = hex.chars().flat_map(|c| [c, c]).collect();
        return weep_theme::Color::parse_hex(&long).ok();
    }
    weep_theme::Color::parse_hex(hex).ok()
}

impl EditorView {
    // ---- what the workspace tells the view ------------------------------------

    /// Whether a server serves this document, and the chars after which it
    /// wants to be asked for completions and signatures.
    pub fn set_smart(
        &mut self,
        on: bool,
        completion_triggers: Vec<char>,
        signature_triggers: Vec<char>,
        cx: &mut Context<Self>,
    ) {
        self.smart.on = on;
        self.smart.completion_triggers = completion_triggers;
        self.smart.signature_triggers = signature_triggers;
        if !on {
            self.close_smart_popups(cx);
            self.smart.fixes.clear();
        }
        cx.notify();
    }

    /// The server's completions for the request made at buffer `version`.
    pub fn show_completions(
        &mut self,
        candidates: Vec<Candidate>,
        version: u64,
        is_incomplete: bool,
        explicit: bool,
        cx: &mut Context<Self>,
    ) {
        if !self.smart.on {
            return;
        }
        self.open_completions(candidates, version, is_incomplete, explicit, cx);
    }

    /// M10: the file's snippets alone in the popup, for a view no server
    /// serves (Ctrl+Space, or a word typed): Fleet lists its own snippets
    /// so while Smart Mode is off or starting.
    pub fn show_snippet_completions(&mut self, explicit: bool, cx: &mut Context<Self>) {
        let version = self.version(cx);
        self.open_completions(Vec::new(), version, false, explicit, cx);
    }

    fn snippets_after_parse(&mut self, version: u64, cx: &mut Context<Self>) {
        self.smart.pending_snippets = Some(cx.observe(&self.document, move |this, doc, cx| {
            let doc = doc.read(cx);
            if doc.syntax_pending() {
                return;
            }
            this.smart.pending_snippets = None;
            if doc.buffer.version() == version && this.smart.completion.is_none() {
                this.show_snippet_completions(false, cx);
            }
        }));
    }

    /// The popup over `candidates` and the file's snippets (as rows matched
    /// by their prefix, after the server's on equal scores).
    fn open_completions(
        &mut self,
        mut candidates: Vec<Candidate>,
        version: u64,
        is_incomplete: bool,
        explicit: bool,
        cx: &mut Context<Self>,
    ) {
        if self.smart.away {
            return;
        }
        self.smart.pending_snippets = None;
        let caret = self.caret(cx);
        if !explicit && self.document.read(cx).syntax_pending() {
            if candidates.is_empty() && !self.snippet_defs(cx).is_empty() {
                self.snippets_after_parse(version, cx);
            }
        } else if explicit || auto_snippet(self.document.read(cx), caret) {
            candidates.extend(self.snippet_candidates(cx));
        }
        if candidates.is_empty() {
            return;
        }
        // The word starts where the items' edits begin, else at the last
        // non-word char before the caret.
        let start_at_version = candidates
            .iter()
            .filter_map(|c| c.replace.as_ref().map(|r| r.start))
            .min();
        let start = match start_at_version {
            Some(s) => self.adjust_range(s..s, version, cx).start,
            None => self.with_buffer(cx, |_, b| {
                let mut s = caret;
                while s > 0 && b.char_at(s - 1).is_some_and(is_word) {
                    s -= 1;
                }
                s
            }),
        };
        if start > caret {
            return;
        }
        let keep_selected = self.smart.selected_completion().map(p_label);
        self.smart.completion_serial += 1;
        self.smart.completion = Some(CompletionPopup {
            serial: self.smart.completion_serial,
            candidates,
            start,
            version,
            is_incomplete,
            docs_shown: self.smart.docs_wanted,
            ..Default::default()
        });
        self.refilter_completions(cx);
        if let (Some(label), Some(popup)) = (keep_selected, self.smart.completion.as_mut()) {
            if let Some(ix) = popup
                .filtered
                .iter()
                .position(|f| p_label(&popup.candidates[f.ix]) == label)
            {
                popup.selected = ix;
            }
        }
        cx.notify();
    }

    /// M10: a snippet tabstop's choices in the completion popup, each
    /// replacing the tabstop's text (`range`), with or without a server.
    pub(super) fn show_snippet_choices(
        &mut self,
        choices: Vec<String>,
        range: Range<usize>,
        cx: &mut Context<Self>,
    ) {
        let version = self.version(cx);
        let candidates = choices
            .into_iter()
            .enumerate()
            .map(|(i, choice)| Candidate {
                item: CompletionItem {
                    label: choice.clone(),
                    kind: Some(CompletionItemKind::VALUE),
                    sort_text: Some(format!("{i:05}")),
                    insert_text: Some(choice),
                    data: Some(serde_json::Value::String(SNIPPET_CHOICE.into())),
                    ..Default::default()
                },
                server: None,
                replace: Some(range.clone()),
                additional: Vec::new(),
            })
            .collect();
        self.smart.completion_serial += 1;
        self.smart.completion = Some(CompletionPopup {
            serial: self.smart.completion_serial,
            candidates,
            start: range.start,
            version,
            ..Default::default()
        });
        self.refilter_completions(cx);
        cx.notify();
    }

    /// Item `ix` of the open completion popup, with the popup's serial
    /// (what its resolved documentation is handed back with).
    pub fn completion_item(&self, ix: usize) -> Option<(u64, Candidate)> {
        let popup = self.smart.completion.as_ref()?;
        Some((popup.serial, popup.candidates.get(ix)?.clone()))
    }

    /// The resolved documentation of item `ix` of popup `serial`, for the
    /// pane: dropped when another popup or item is up since.
    pub fn set_completion_docs(
        &mut self,
        serial: u64,
        ix: usize,
        lines: Vec<Line>,
        cx: &mut Context<Self>,
    ) {
        if let Some(popup) = self.smart.completion.as_mut() {
            let open = popup
                .filtered
                .get(popup.selected)
                .map(|f| (popup.serial, f.ix));
            if docs_fit(open, serial, ix) {
                popup.docs = Some(lines);
                popup.docs_for = Some(ix);
                cx.notify();
            }
        }
    }

    pub fn show_signature(&mut self, help: Option<SignatureHelp>, cx: &mut Context<Self>) {
        self.smart.signature = help
            .filter(|h| !h.signatures.is_empty() && !self.smart.away)
            .map(|help| SignaturePopup { help });
        cx.notify();
    }

    /// The documentation at `anchor` (`show-documentation`, or the pointer
    /// resting on a symbol); empty lines close the popup.
    pub fn show_hover(
        &mut self,
        lines: Vec<Line>,
        anchor: usize,
        range: Option<Range<usize>>,
        from_mouse: bool,
        cx: &mut Context<Self>,
    ) {
        if from_mouse && !self.smart.still_hovering(anchor, range.as_ref()) {
            return;
        }
        self.smart.over_hover = false;
        self.smart.hover_close = None;
        self.smart.hover_select = None;
        self.smart.hover_selecting = false;
        if !lines.is_empty() && self.smart.hover_history.last() != Some(&lines) {
            let history = &mut self.smart.hover_history;
            history.push(lines.clone());
            if history.len() > HOVER_HISTORY {
                history.remove(0);
            }
        }
        self.smart.hover_at = self.smart.hover_history.len().saturating_sub(1);
        self.smart.hover = (!lines.is_empty()).then_some(HoverPopup {
            lines,
            anchor,
            range,
            from_mouse,
            moved: Point::default(),
            size: None,
            menu: false,
        });
        self.smart.hover_drag = None;
        cx.notify();
    }

    /// The problem at index `problem` now, as its fixes are asked for.
    pub fn fix_key(&self, problem: usize, cx: &mut App) -> Option<FixKey> {
        FixKey::of(&self.problems(cx), problem)
    }

    /// The fix titles of a lane that keeps the actions itself (the crates
    /// lane's), for the problem at index `problem` now, the primary first.
    pub fn set_fixes(&mut self, problem: usize, titles: Vec<String>, cx: &mut Context<Self>) {
        if let Some(key) = self.fix_key(problem, cx) {
            self.set_server_fixes(key, titles, Vec::new(), cx);
        }
    }

    /// The servers' fixes for the problem `key`, the primary first, with
    /// their titles: dropped when the problem is no longer asked about or
    /// no longer at its index.
    pub fn set_server_fixes(
        &mut self,
        key: FixKey,
        titles: Vec<String>,
        fixes: Vec<Fix>,
        cx: &mut Context<Self>,
    ) {
        let problems = self.problems(cx);
        if self.smart.fixes.answer(key, titles, fixes, &problems) {
            cx.notify();
        }
    }

    /// Capture the action before closing the menu can discard its answer.
    pub(super) fn apply_problem_fix(&mut self, problem: usize, fix: usize, cx: &mut Context<Self>) {
        if let Some(event) = self.smart.fixes.selection(problem, fix, &self.problems(cx)) {
            cx.emit(event);
        }
    }

    /// Row `item` of the fixes of the problem at index `problem`, when it
    /// is still the problem they were asked for.
    pub fn problem_fix(
        &self,
        problem: usize,
        item: usize,
        cx: &mut App,
    ) -> Option<(FixStamp, Fix)> {
        let problems = self.problems(cx);
        self.smart.fixes.fix(problem, item, &problems)
    }

    /// A problem's fix resolved: it replaces row `item` of the answer it
    /// was taken from (`stamp`); false when that answer is gone.
    pub fn resolve_problem_fix(&mut self, stamp: &FixStamp, item: usize, fix: Fix) -> bool {
        self.smart.fixes.resolved(stamp, item, fix)
    }

    /// `show-documentation` while the completion popup is open toggles its
    /// documentation pane, which then stays for later popups; `false` when
    /// no popup is open (the workspace then asks for the hover at the caret).
    pub fn toggle_completion_docs(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(popup) = self
            .smart
            .completion
            .as_mut()
            .filter(|p| p.selected_item().is_some())
        else {
            return false;
        };
        popup.docs_shown = !popup.docs_shown;
        self.smart.docs_wanted = popup.docs_shown;
        if popup.docs_shown {
            self.request_docs(cx);
        }
        cx.notify();
        true
    }

    /// Watches the view's focus once (see [`SmartState::blur`]).
    pub(super) fn watch_smart_blur(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.smart.blur.is_some() {
            return;
        }
        let handle = self.focus_handle.clone();
        let out = cx.on_focus_out(&handle, window, |this, _, _, cx| {
            this.helix_flush(cx);
            this.close_status(cx);
            this.smart.away = true;
            this.read_only_hint = None;
            this.close_smart_popups(cx);
        });
        let back = cx.on_focus_in(&handle, window, |this, _, _| this.smart.away = false);
        self.smart.blur = Some([out, back]);
    }

    pub fn close_smart_popups(&mut self, cx: &mut Context<Self>) {
        self.hide_problem_hover();
        self.smart.close_popups();
        cx.notify();
    }

    // ---- keys ------------------------------------------------------------------

    pub(super) fn smart_move_up(&mut self, a: &MoveUp, w: &mut Window, cx: &mut Context<Self>) {
        // M9: an open macro expansion scrolls by the arrows and the pages.
        if self.scroll_macro_expansion(-1, false, cx) {
            return;
        }
        if !self.quick_fix_step(Move::Up, cx) && !self.complete_step(Move::Up, cx) {
            self.move_up(a, w, cx);
        }
    }

    pub(super) fn smart_move_down(&mut self, a: &MoveDown, w: &mut Window, cx: &mut Context<Self>) {
        if self.scroll_macro_expansion(1, false, cx) {
            return;
        }
        if !self.quick_fix_step(Move::Down, cx) && !self.complete_step(Move::Down, cx) {
            self.move_down(a, w, cx);
        }
    }

    pub(super) fn smart_page_up(&mut self, a: &PageUp, w: &mut Window, cx: &mut Context<Self>) {
        if self.scroll_macro_expansion(-1, true, cx) {
            return;
        }
        if !self.quick_fix_step(Move::PageUp, cx) && !self.complete_step(Move::PageUp, cx) {
            self.page_up(a, w, cx);
        }
    }

    pub(super) fn smart_page_down(&mut self, a: &PageDown, w: &mut Window, cx: &mut Context<Self>) {
        if self.scroll_macro_expansion(1, true, cx) {
            return;
        }
        if !self.quick_fix_step(Move::PageDown, cx) && !self.complete_step(Move::PageDown, cx) {
            self.page_down(a, w, cx);
        }
    }

    pub(super) fn smart_newline(&mut self, a: &Newline, w: &mut Window, cx: &mut Context<Self>) {
        // A Markdown table's cell: Enter's `<br/>`, Shift+Enter's new row.
        if !self.quick_fix_accept(cx)
            && !self.accept_completion(cx)
            && !self.md_table_newline(w.modifiers().shift, cx)
        {
            self.newline(a, w, cx);
        }
    }

    /// Tab: the completion popup's item first, then a snippet session's
    /// next tabstop, then the snippet whose prefix ends at the caret
    /// (Fleet's `insert-snippet`), then the indent.
    pub(super) fn smart_tab(&mut self, a: &Tab, w: &mut Window, cx: &mut Context<Self>) {
        if !self.accept_completion(cx)
            && !self.snippet_step(true, cx)
            && !self.expand_prefix(cx)
            && !self.md_table_tab(true, cx)
        {
            self.tab(a, w, cx);
        }
    }

    /// Escape closes the completion popup first, then the others, then
    /// does what it always did.
    pub(super) fn smart_cancel(&mut self, a: &Cancel, w: &mut Window, cx: &mut Context<Self>) {
        if self.read_only_hint.take().is_some() {
            cx.notify();
            return;
        }
        if self.close_status(cx) || self.close_macro_expansion(cx) {
            return;
        }
        if self.close_quick_fixes(cx) {
            return;
        }
        if self.problem_tooltip_shown {
            self.hide_problem_hover();
            self.smart.hover = None;
            cx.notify();
            return;
        }
        // A Markdown table's toolbar (`editor/md_table.rs`).
        if self.md_table_close(cx) {
            return;
        }
        // A Markdown selection's toolbar (`editor/md_select.rs`).
        if self.md_select_close(cx) {
            return;
        }
        if self
            .smart
            .completion
            .take()
            .is_some_and(|p| p.selected_item().is_some())
        {
            cx.notify();
            return;
        }
        if self.smart.signature.is_some() || self.smart.hover.is_some() {
            self.smart.signature = None;
            self.smart.hover = None;
            cx.notify();
            return;
        }
        if self.interline.is_some() {
            cx.emit(EditorEvent::CloseInterline);
            return;
        }
        // M10: a snippet session ends before the carets go back to one.
        if self.end_snippet(cx) {
            return;
        }
        self.cancel(a, w, cx);
    }

    pub(super) fn complete_step(&mut self, mv: Move, cx: &mut Context<Self>) -> bool {
        let Some(popup) = self.smart.completion.as_mut() else {
            return false;
        };
        let Some(next) = popup.next_selection(mv) else {
            return false;
        };
        popup.selected = next;
        popup.docs = None;
        popup.docs_for = None;
        if popup.docs_shown {
            self.request_docs(cx);
        }
        cx.notify();
        true
    }

    /// The selected completion goes in: its edit (or its text over the
    /// typed prefix) and its additional edits in one undo step, a snippet
    /// as plain text with its first tabstop selected.
    fn accept_completion(&mut self, cx: &mut Context<Self>) -> bool {
        self.helix_flush(cx);
        let Some(popup) = self.smart.completion.take() else {
            return false;
        };
        let Some(candidate) = popup.selected_item() else {
            return false;
        };
        let item = &candidate.item;
        // M10: a snippet's choice goes to every occurrence of its tabstop.
        if item.data.as_ref().and_then(|d| d.as_str()) == Some(SNIPPET_CHOICE)
            && self.accept_snippet_choice(&item.label, cx)
        {
            cx.notify();
            return true;
        }
        let caret = self.caret(cx);
        let range = match &candidate.replace {
            Some(r) => self.adjust_range(r.clone(), popup.version, cx),
            None => {
                self.adjust_range(popup.start..popup.start, popup.version, cx)
                    .start..caret
            }
        };
        let range = range.start
            ..range
                .end
                .max(caret)
                .min(self.with_buffer(cx, |_, b| b.len_chars()));
        let raw = match &item.text_edit {
            Some(weep_lsp::lsp_types::CompletionTextEdit::Edit(e)) => e.new_text.clone(),
            Some(weep_lsp::lsp_types::CompletionTextEdit::InsertAndReplace(e)) => {
                e.new_text.clone()
            }
            None => item
                .insert_text
                .clone()
                .unwrap_or_else(|| item.label.clone()),
        };
        // M10: a snippet runs a session on its tabstops (`editor/snippet.rs`).
        let (text, select, expansion) =
            if item.insert_text_format == Some(InsertTextFormat::SNIPPET) {
                let own = item.data.as_ref().and_then(|d| d.as_str()) == Some(SNIPPET_DEF);
                let expansion = self.expand_completion_snippet(&raw, own, cx);
                (
                    expansion.text.clone(),
                    expansion.first_stop(),
                    Some(expansion),
                )
            } else {
                (raw, None, None)
            };
        let mut edits: Vec<(Range<usize>, String)> = vec![(range.clone(), text.clone())];
        // Chars inserted before the word by the additional edits move it.
        let mut shift: isize = 0;
        for change in &candidate.additional {
            let r = self.adjust_range(change.range.clone(), popup.version, cx);
            // The protocol forbids one over the word itself: it is left out.
            if r.start < range.end && range.start < r.end {
                continue;
            }
            if r.end <= range.start {
                shift += change.text.chars().count() as isize - (r.end - r.start) as isize;
            }
            edits.push((r, change.text.clone()));
        }
        self.replace_ranges(edits, cx);
        let base = (range.start as isize + shift).max(0) as usize;
        if let Some(expansion) = expansion {
            if self.start_completion_snippet(base, expansion, cx) {
                self.after_move(cx);
                cx.emit(EditorEvent::Accepted {
                    command: item.command.clone(),
                });
                cx.notify();
                return true;
            }
        }
        let (s, e) = match select {
            Some(sel) => (base + sel.start, base + sel.end),
            None => {
                let end = base + text.chars().count();
                (end, end)
            }
        };
        self.go(cx, |c, b| c.select(b, s, e));
        self.after_move(cx);
        cx.emit(EditorEvent::Accepted {
            command: item.command.clone(),
        });
        cx.notify();
        true
    }

    // ---- typing and moving --------------------------------------------------------

    /// After a typed char: the open popup refilters (a trigger char asks
    /// again), else a word or trigger char schedules the auto popup
    /// (`completion.autoPopupDelay`); a signature trigger asks for the
    /// parameter info.
    pub(super) fn smart_typed(&mut self, text: &str, cx: &mut Context<Self>) {
        if !self.smart.on {
            // M10: without a server, a word typed brings the file's snippets
            // up after the same delay (an open popup refilters on the edit).
            let word = text.chars().last().is_some_and(is_word);
            if word
                && !self.read_only
                && self.smart.completion.is_none()
                && !self.snippet_defs(cx).is_empty()
            {
                self.schedule_auto_completion(cx);
            }
            return;
        }
        let Some(c) = text.chars().last() else { return };
        if self.smart.signature_triggers.contains(&c) {
            cx.emit(EditorEvent::SignatureHelp);
        }
        if self.smart.completion.is_some() {
            if self.smart.completion_triggers.contains(&c) {
                cx.emit(EditorEvent::Completion { explicit: false });
            } else if !is_word(c) {
                self.smart.completion = None;
                cx.notify();
            }
            return;
        }
        if is_word(c) || self.smart.completion_triggers.contains(&c) {
            self.schedule_auto_completion(cx);
        }
    }

    fn schedule_auto_completion(&mut self, cx: &mut Context<Self>) {
        let delay = cx
            .global::<AppSettings>()
            .settings
            .completion_auto_popup_delay_ms();
        self.smart.auto_task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(delay))
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.smart.completion.is_some() {
                    return;
                }
                if this.smart.on {
                    cx.emit(EditorEvent::Completion { explicit: false });
                } else {
                    this.show_snippet_completions(false, cx);
                }
            });
        }));
    }

    /// M10: Undo and Redo close the completion popup and drop an auto
    /// popup still waiting (Fleet's: Ctrl+Z on the typed prefix took it and
    /// the popup, `fixes/c4041.png`).
    pub(super) fn smart_after_history(&mut self) {
        self.hide_problem_hover();
        self.smart.dismiss_quick_fixes();
        self.smart.completion = None;
        self.smart.cancel_auto_completion();
    }

    pub(super) fn smart_after_edit(&mut self, cx: &mut Context<Self>) {
        self.smart.cancel_auto_completion();
        self.hide_problem_hover();
        self.smart.hover = None;
        self.smart.dismiss_quick_fixes();
        // M9: the expansion was of the text before the edit.
        self.macro_expansion = None;
        if self.smart.completion.is_some() {
            self.refilter_completions(cx);
            if self
                .smart
                .completion
                .as_ref()
                .is_some_and(|p| p.is_incomplete)
            {
                cx.emit(EditorEvent::Completion { explicit: false });
            }
        }
        if self.smart.signature.is_some() {
            cx.emit(EditorEvent::SignatureHelp);
        }
    }

    pub(super) fn smart_after_move(&mut self, cx: &mut Context<Self>) {
        self.smart.cancel_auto_completion();
        self.hide_problem_hover();
        self.smart.dismiss_quick_fixes();
        if self.smart.hover.as_ref().is_some_and(|h| !h.from_mouse) {
            self.smart.hover = None;
        }
        if let Some(popup) = &self.smart.completion {
            let start = self
                .adjust_range(popup.start..popup.start, popup.version, cx)
                .start;
            let caret = self.caret(cx);
            let in_word = caret >= start
                && self.with_buffer(cx, |_, b| {
                    (start..caret).all(|i| b.char_at(i).is_some_and(is_word))
                });
            if !in_word {
                self.smart.completion = None;
            }
        }
        if self.smart.signature.is_some() {
            cx.emit(EditorEvent::SignatureHelp);
        }
    }

    /// Matches the typed prefix against the items (the Goto matcher), best
    /// first; the server's order breaks ties through `sortText`.
    fn refilter_completions(&mut self, cx: &mut Context<Self>) {
        // A selection (a snippet's choice) is replaced, so the prefix ends
        // where it starts.
        let caret = self.selection_range(cx).start.min(self.caret(cx));
        let Some(popup) = self.smart.completion.as_mut() else {
            return;
        };
        let buffer = &self.document.read(cx).buffer;
        // A place at the request's version, moved through the edits since.
        let edits = buffer.edits_since(popup.version);
        let adjust = |s: usize| edits.iter().flatten().fold(s, |s, e| e.adjust(s));
        let start = adjust(popup.start);
        let prefix: String = buffer.slice(start.min(caret)..caret);
        let mut filtered: Vec<Filtered> = popup
            .candidates
            .iter()
            .enumerate()
            .filter_map(|(ix, c)| {
                let text = c.item.filter_text.as_deref().unwrap_or(&c.item.label);
                // Each item is matched against the text its own edit
                // replaces: servers answering together may start them at
                // different places (Astro's: Emmet's `{title.}` from the
                // brace, TypeScript's `charAt` after the dot).
                let own = c.replace.as_ref().map(|r| adjust(r.start));
                let own_prefix;
                let prefix = match own {
                    Some(own) if own != start && own <= caret => {
                        own_prefix = buffer.slice(own..caret);
                        &own_prefix
                    }
                    _ => &prefix,
                };
                let m = fuzzy_match(prefix, text)?;
                let positions = if text == c.item.label {
                    m.positions
                } else {
                    Vec::new()
                };
                Some(Filtered {
                    ix,
                    score: m.score,
                    positions,
                })
            })
            .collect();
        let candidates = &popup.candidates;
        filtered.sort_by(|a, b| {
            let ca = &candidates[a.ix].item;
            let cb = &candidates[b.ix].item;
            b.score
                .cmp(&a.score)
                .then_with(|| {
                    cb.preselect
                        .unwrap_or(false)
                        .cmp(&ca.preselect.unwrap_or(false))
                })
                .then_with(|| {
                    ca.sort_text
                        .as_deref()
                        .unwrap_or(&ca.label)
                        .cmp(cb.sort_text.as_deref().unwrap_or(&cb.label))
                })
        });
        popup.filtered = filtered;
        popup.selected = 0;
        popup.scroll_top = 0;
        popup.followed = None;
        popup.wheel = 0.;
        popup.tui_scroll.reset();
        popup.docs = None;
        popup.docs_for = None;
        if popup.docs_shown {
            self.request_docs(cx);
        }
        self.smart.clear_empty_completion();
    }

    fn request_docs(&mut self, cx: &mut Context<Self>) {
        if let Some(popup) = &self.smart.completion {
            if let Some(f) = popup.filtered.get(popup.selected) {
                if popup.docs_for != Some(f.ix) {
                    cx.emit(EditorEvent::ResolveCompletion(f.ix));
                }
            }
        }
    }

    /// The pointer rests on a char: after `editor.hoverTooltipDelayMs` the
    /// documentation there is asked for (when no problem claims the spot).
    pub(super) fn smart_track_pointer(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) {
        if !self.smart.on || !self.options.problem_tooltip {
            return;
        }
        // On the card: it stays, and nothing under it is asked about.
        let held = self.smart.hover.as_ref().is_some_and(|h| h.menu);
        if (self.smart.over_hover
            || held
            || self.smart.hover_drag.is_some()
            || self.smart.hover_selecting)
            && self.smart.hover.is_some()
        {
            self.smart.hover_close = None;
            return;
        }
        let offset = self.offset_at_point(position, cx);
        if offset == self.smart.pointer_offset {
            return;
        }
        self.smart.pointer_offset = offset;
        self.smart.pointer_epoch += 1;
        self.smart.pointer_task = None;
        // A mouse popup stays while the pointer is within its symbol.
        if let Some(h) = &self.smart.hover {
            let inside = h.from_mouse
                && offset.is_some_and(|o| {
                    h.range.as_ref().is_some_and(|r| r.contains(&o)) || o == h.anchor
                });
            if inside {
                self.smart.hover_close = None;
            } else if h.from_mouse && self.smart.hover_close.is_none() {
                // The card waits for the pointer to reach it.
                self.smart.hover_close = Some(cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(HOVER_LINGER).await;
                    let _ = this.update(cx, |this, cx| {
                        this.smart.hover_close = None;
                        if !this.smart.over_hover {
                            this.smart.hover = None;
                            cx.notify();
                        }
                    });
                }));
            }
        }
        let Some(offset) = offset else { return };
        let epoch = self.smart.pointer_epoch;
        let delay = cx
            .global::<AppSettings>()
            .settings
            .editor_hover_tooltip_delay_ms();
        self.smart.pointer_task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(delay))
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.smart.pointer_epoch == epoch
                    && this.smart.selected_completion().is_none()
                    && this.smart.quick_fixes.is_none()
                {
                    cx.emit(EditorEvent::Hover {
                        offset,
                        mouse: true,
                    });
                }
            });
        }));
    }

    /// The status bar's symbol crumb (`editor.showNavBar`): Fleet appends
    /// one name after the path, with or without a server, that of the
    /// innermost symbol around the caret, and none where that symbol has
    /// no name to give (`weep_syntax::crumb_at`; seen per construct,
    /// `docs/fleet-probe.md`, "The crumbs' rule").
    pub fn nav_chain(&mut self, cx: &mut App) -> Vec<String> {
        let offset = self.caret(cx);
        self.document
            .update(cx, |doc, _| doc.crumb(offset))
            .into_iter()
            .collect()
    }

    // ---- geometry ----------------------------------------------------------------

    /// A char's cell, relative to the editor element's origin, or with
    /// `caret` the caret's before it (inlay hints may be between the two).
    pub(super) fn char_bounds(
        &mut self,
        offset: usize,
        caret: bool,
        window: &mut Window,
        cx: &App,
    ) -> Bounds<Pixels> {
        self.sync_map(cx);
        let doc = self.document.read(cx);
        let offset = offset.min(doc.buffer.len_chars());
        let at = doc.buffer.offset_to_point(offset);
        let theme = cx.global::<Theme>();
        let (line, col) = self.map.display_line_at(&doc.buffer, at);
        let shaped =
            shape_display_line(&line, &[], theme, self.tm.font_size, &self.options, window);
        let byte = if caret {
            line.display_byte_for_char(col)
        } else {
            line.display_range(col, col).start
        };
        let x = shaped.x_for_index(byte) + self.wrap_x_at(at);
        let lh = self.line_height();
        let d = self.map.display_row(at.row, at.column);
        Bounds::new(
            point(
                self.text_offset() + px(self.tm.gutter_width) + x - self.scroll_x,
                self.map.top(d) - self.scroll_y,
            ),
            size(self.space_px, lh),
        )
    }

    /// The problem whose card is expanded, as the widget decides it.
    fn expanded_problem(&mut self, cx: &mut Context<Self>) -> Option<usize> {
        if !self.problems_open {
            return None;
        }
        let problems = self.problems(cx);
        let head = self.with_buffer(cx, |c, _| c.selection.head);
        let at_caret = problems
            .iter()
            .position(|p| p.range.start <= head && head <= p.range.end.max(p.range.start + 1));
        at_caret.or(self.problem_expanded.filter(|ix| *ix < problems.len()))
    }

    // ---- rendering ---------------------------------------------------------------

    pub(super) fn render_smart(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let mut out = Vec::new();
        // Spelling fixes and snippet choices work without a language server.
        if !self.smart.on && self.smart.completion.is_none() && !self.quick_fixes_open() {
            return out;
        }
        if self.smart.on {
            let expanded = self.expanded_problem(cx);
            let hovered = self.problem_hovered.filter(|_| self.problem_tooltip_shown);
            let problems = self.problems(cx);
            for key in self.smart.sync_fixes(&problems, expanded, hovered) {
                cx.emit(EditorEvent::ProblemFixes(key.index));
            }
        }
        let theme = cx.global::<Theme>().clone();
        let m = *cx.global::<Metrics>();
        let bounds = self.last_bounds;
        if crate::skin::Skin::current(cx) == crate::skin::Skin::Tui {
            let cell = crate::skin::Cell::current(cx);
            if self.smart.selected_completion().is_some() {
                out.extend(self.render_completion_tui(&theme, m, bounds, cell, window, cx));
            }
            if self.smart.signature.is_some() {
                out.extend(self.render_signature_tui(&theme, m, bounds, cell, window, cx));
            }
            if self.smart.hover.is_some() && !self.problem_card_shown() {
                out.extend(self.render_hover_tui(&theme, m, bounds, cell, window, cx));
            }
            if self.smart.quick_fixes.is_some() {
                out.extend(self.render_quick_fixes_tui(&theme, m, bounds, cell, window, cx));
            }
            return out;
        }
        let lh = self.line_height();
        if self.smart.selected_completion().is_some() {
            out.extend(self.render_completion(&theme, &m, bounds, window, cx));
        }
        if self.smart.signature.is_some() {
            out.extend(self.render_signature(&theme, &m, bounds, lh, window, cx));
        }
        // M10: over a problem the documentation is in the problem's card.
        if self.smart.hover.is_some() && !self.problem_card_shown() {
            out.extend(self.render_hover(&theme, &m, bounds, lh, window, cx));
        }
        if self.smart.quick_fixes.is_some() {
            out.extend(self.render_quick_fixes(&theme, &m, bounds, lh, window, cx));
        }
        out
    }

    /// Whether the pointer's problem card is up (the documentation on hover
    /// goes into it, M10).
    fn problem_card_shown(&self) -> bool {
        self.problem_tooltip_shown
            && self.problem_hovered.is_some()
            && self.smart.hover.as_ref().is_some_and(|h| h.from_mouse)
    }

    /// A popup frame in `popup.*` colours at an element-relative position.
    pub(super) fn frame(theme: &Theme, m: &Metrics, at: Point<Pixels>) -> gpui::Div {
        div()
            .absolute()
            .left(at.x)
            .top(at.y)
            .occlude()
            .map(|d| theme.ui_text(d))
            .text_color(theme.popup_text)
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
    }

    /// Above the anchor's row when there is room, else under it.
    pub(super) fn place_above(
        anchor: Bounds<Pixels>,
        height: Pixels,
        element: Bounds<Pixels>,
        lh: Pixels,
        gap: Pixels,
    ) -> Pixels {
        let above = anchor.origin.y - gap - height;
        if above >= px(0.) {
            above
        } else {
            (anchor.origin.y + lh + gap).min((element.size.height - height).max(px(0.)))
        }
    }

    fn render_completion(
        &mut self,
        theme: &Theme,
        m: &Metrics,
        bounds: Bounds<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let start = {
            let p = self.smart.completion.as_ref().expect("open");
            self.adjust_range(p.start..p.start, p.version, cx).start
        };
        self.sync_map(cx);
        let caret = self.caret(cx);
        let buffer = &self.document.read(cx).buffer;
        let at = buffer.offset_to_point(caret);
        if self.map.is_hidden(at.row) {
            self.smart.completion = None;
            return Vec::new();
        }
        let first = buffer.offset_to_point(start.min(buffer.len_chars()));
        let same_row = self.map.display_row(first.row, first.column)
            == self.map.display_row(at.row, at.column);
        let anchor = self.char_bounds(if same_row { start } else { caret }, true, window, cx);
        let font_size = self.tm.font_size;
        let popup = self.smart.completion.as_mut().expect("open");
        let Some(CompletionPage {
            y,
            height,
            rows: max_rows,
        }) = popup.page(anchor, bounds.size.height, m)
        else {
            self.smart.completion = None;
            return Vec::new();
        };
        let total = popup.filtered.len();
        let scroll_top = popup.scroll_top;
        let width = px(m.completion_width).min(bounds.size.width);
        // The labels line up with the completed word; the frame starts the
        // disc column before it.
        let mut x = (anchor.origin.x - px(m.completion_label_x))
            .min(bounds.size.width - width)
            .max(px(0.));
        // The documentation pane sits beside the popup on the right, else on
        // the left; when neither side has room, the popup moves left.
        let docs_width = px(m.completion_docs_width);
        let docs_gap = px(m.completion_docs_gap);
        let docs_x = if !popup.docs_shown {
            None
        } else if x + width + docs_gap + docs_width <= bounds.size.width {
            Some(x + width + docs_gap)
        } else if x - docs_gap - docs_width >= px(0.) {
            Some(x - docs_gap - docs_width)
        } else {
            x = (bounds.size.width - width - docs_gap - docs_width).max(px(0.));
            Some(x + width + docs_gap)
        };
        let selected = popup.selected;
        let disc_box = m.completion_label_x - m.completion_pad - m.completion_icon_x;
        let rows: Vec<AnyElement> = popup
            .filtered
            .iter()
            .enumerate()
            .skip(popup.scroll_top)
            .take(max_rows)
            .map(|(row_ix, f)| {
                let item = &popup.candidates[f.ix].item;
                let is_selected = row_ix == selected;
                let label_detail = item.label_details.as_ref().and_then(|d| d.detail.clone());
                let description = item
                    .label_details
                    .as_ref()
                    .and_then(|d| d.description.clone())
                    .or_else(|| item.detail.clone());
                let label_chars: Vec<char> = item.label.chars().collect();
                let mut runs: Vec<(String, bool)> = Vec::new();
                for (i, c) in label_chars.iter().enumerate() {
                    let matched = f.positions.contains(&i);
                    match runs.last_mut() {
                        Some((text, m)) if *m == matched => text.push(*c),
                        _ => runs.push((c.to_string(), matched)),
                    }
                }
                let text_color = if is_selected {
                    theme.list_text_focused
                } else {
                    theme.list_text
                };
                let deprecated = item.deprecated.unwrap_or(false)
                    || item.tags.as_ref().is_some_and(|t| {
                        t.contains(&weep_lsp::lsp_types::CompletionItemTag::DEPRECATED)
                    });
                let disc = kind_disc(item.kind);
                let swatch = colour_of(item).map(crate::theme::to_hsla);
                div()
                    .id(ElementId::NamedInteger(
                        "completion-row".into(),
                        row_ix as u64,
                    ))
                    .h(px(m.completion_row))
                    .w_full()
                    .flex()
                    .items_center()
                    .pl(px(m.completion_icon_x))
                    .pr(px(m.completion_pad_right))
                    .rounded(px(m.popup_row_radius))
                    .cursor_pointer()
                    .font(gpui::font(theme.mono_font.clone()))
                    .text_size(px(font_size))
                    .when(is_selected, |d| d.bg(theme.list_bg_focused))
                    .when(!is_selected, |d| d.hover(|s| s.bg(theme.list_bg_hovered)))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if let Some(p) = this.smart.completion.as_mut() {
                            p.selected = row_ix;
                        }
                        this.accept_completion(cx);
                    }))
                    .child(
                        div()
                            .w(px(disc_box))
                            .h(px(m.completion_icon))
                            .flex_shrink_0()
                            .flex()
                            .items_center()
                            .children(disc.map(|letter| {
                                div()
                                    .size(px(m.completion_icon))
                                    .line_height(px(m.completion_icon))
                                    .rounded_full()
                                    .bg(theme.icon_red)
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .font(theme.ui_font.clone())
                                    .text_size(px(m.completion_icon * 0.7))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(theme.text_bright)
                                    .child(letter)
                            }))
                            .children(swatch.map(|colour| {
                                div()
                                    .size(px(m.completion_icon))
                                    .rounded(px(m.popup_row_radius))
                                    .border_1()
                                    .border_color(theme.text_tertiary)
                                    .bg(colour)
                            })),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .min_w_0()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_color(text_color)
                            .when(deprecated, |d| d.line_through())
                            .children(runs.into_iter().map(|(text, matched)| {
                                div()
                                    .when(matched, |d| {
                                        d.text_color(theme.completion_match_text)
                                            .bg(theme.completion_match_bg)
                                    })
                                    .child(SharedString::from(text))
                            }))
                            .children(label_detail.map(|d| {
                                div()
                                    .text_color(theme.list_text_secondary)
                                    .child(SharedString::from(d))
                            }))
                            .children(description.map(|d| {
                                div()
                                    .ml(px(m.completion_detail_gap))
                                    .overflow_hidden()
                                    .text_color(theme.list_text_secondary)
                                    .child(crate::label::fitted(d))
                            })),
                    )
                    .into_any_element()
            })
            .collect();
        // More items than rows: the wheel scrolls them and the popup's bar
        // shows where, both by whole rows.
        let row = m.completion_row;
        let wheel = cx.listener(move |this, e: &gpui::ScrollEvent, _, cx| {
            cx.stop_propagation();
            let Some(p) = this.smart.completion.as_mut() else {
                return;
            };
            p.wheel -= f32::from(e.delta.pixel_delta(px(row)).y);
            let rows = (p.wheel / row).trunc();
            p.wheel -= rows * row;
            let top = p.scroll_top.saturating_add_signed(rows as isize);
            p.scroll_top = completion_top(top, None, p.filtered.len(), max_rows);
            cx.notify();
        });
        let editor = cx.entity();
        let source = crate::scrollbar::Source::Values {
            extent: max_rows as f32 * row,
            content: total as f32 * row,
            scroll: scroll_top as f32 * row,
            set: std::rc::Rc::new(move |scroll, _, cx| {
                editor.update(cx, |this, cx| {
                    if let Some(p) = this.smart.completion.as_mut() {
                        let top = (scroll / row).round().max(0.) as usize;
                        p.scroll_top = completion_top(top, None, p.filtered.len(), max_rows);
                        cx.notify();
                    }
                })
            }),
        };
        let bar = crate::scrollbar::bar(
            "completion-scrollbar",
            source,
            gpui::Axis::Vertical,
            m.popup_scrollbar_thumb,
            false,
            theme,
            m,
            window,
            cx,
        )
        .absolute()
        .top(px(m.completion_pad))
        .bottom(px(m.completion_pad))
        .right_0()
        .w(px(crate::scrollbar::zone(m.popup_scrollbar_thumb, m)));
        let mut out = vec![Self::frame(theme, m, point(x, y))
            .w(width)
            .h(height)
            .p(px(m.completion_pad))
            .flex()
            .flex_col()
            .on_scroll(wheel)
            .children(rows)
            .child(bar)
            .into_any_element()];
        if let (Some(docs_x), Some(docs)) = (docs_x, popup.docs.clone()) {
            // "No documentation" is Fleet's wording for an item without any.
            let lines = if docs.is_empty() {
                vec![Line {
                    text: "No documentation".into(),
                    ..Line::default()
                }]
            } else {
                docs
            };
            let docs_y = y.min((bounds.size.height - px(m.smart_popup_max_height)).max(px(0.)));
            out.push(
                Self::frame(theme, m, point(docs_x, docs_y))
                    .w(docs_width)
                    .max_h(px(m.smart_popup_max_height))
                    .overflow_hidden()
                    .px(px(m.smart_popup_pad_x))
                    .py(px(m.smart_popup_pad_y))
                    .flex()
                    .flex_col()
                    .children(Self::markup_lines(&lines, theme, m))
                    .into_any_element(),
            );
        }
        out
    }

    /// Markdown lines as elements: code in the editor face, a rule as a
    /// separator, prose wrapped.
    pub(super) fn markup_lines(lines: &[Line], theme: &Theme, m: &Metrics) -> Vec<AnyElement> {
        lines
            .iter()
            .enumerate()
            .map(|(ix, line)| {
                if let Some(url) = line.link.clone() {
                    // A line that is a link: opened on a click alone.
                    div()
                        .id(("hover-link", ix))
                        .line_height(px(m.smart_popup_line))
                        .text_color(theme.link)
                        .cursor_pointer()
                        .child(SharedString::from(format!("{} ↗", line.text)))
                        .on_click(move |_, _, cx| {
                            if crate::markdown_preview::openable_url(&url) {
                                cx.open_url(&url);
                            }
                        })
                        .into_any_element()
                } else if !line.runs.is_empty() {
                    // Prose with inline code (a chip) and links.
                    let highlights = line.runs.iter().map(|r| {
                        let style = gpui::HighlightStyle {
                            color: r.link.is_some().then_some(theme.link),
                            background_color: r.code.then_some(theme.background_primary),
                            ..Default::default()
                        };
                        (r.range.clone(), style)
                    });
                    let styled = gpui::StyledText::new(SharedString::from(line.text.clone()))
                        .with_highlights(highlights);
                    let (ranges, urls): (Vec<_>, Vec<_>) = line
                        .runs
                        .iter()
                        .filter_map(|r| Some((r.range.clone(), r.link.clone()?)))
                        .unzip();
                    let text = if ranges.is_empty() {
                        styled.into_any_element()
                    } else {
                        gpui::InteractiveText::new(("hover-runs", ix), styled)
                            .on_click(ranges, move |link, _, cx| {
                                if crate::markdown_preview::openable_url(&urls[link]) {
                                    cx.open_url(&urls[link]);
                                }
                            })
                            .into_any_element()
                    };
                    div()
                        .line_height(px(m.smart_popup_line))
                        .child(text)
                        .into_any_element()
                } else if line.title {
                    div()
                        .line_height(px(m.smart_popup_line))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(SharedString::from(line.text.clone()))
                        .into_any_element()
                } else if line.separator {
                    div()
                        .h(px(1.))
                        .my(px(m.smart_popup_pad_y / 2.))
                        .bg(theme.popup_separator)
                        .into_any_element()
                } else if line.code {
                    div()
                        .font(gpui::font(theme.mono_font.clone()))
                        .line_height(px(m.smart_popup_line))
                        .whitespace_nowrap()
                        .child(SharedString::from(if line.text.is_empty() {
                            " ".to_string()
                        } else {
                            line.text.clone()
                        }))
                        .into_any_element()
                } else {
                    div()
                        .line_height(px(m.smart_popup_line))
                        .child(SharedString::from(if line.text.is_empty() {
                            " ".to_string()
                        } else {
                            line.text.clone()
                        }))
                        .into_any_element()
                }
            })
            .collect()
    }

    /// The parameter info card: a "Documentation Ctrl+Shift+I" strip in
    /// `popup.footer.background` over one row per signature, its bottom on
    /// the caret's row (thirteenth pass).
    fn render_signature(
        &mut self,
        theme: &Theme,
        m: &Metrics,
        bounds: Bounds<Pixels>,
        lh: Pixels,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let caret = self.caret(cx);
        let anchor = self.char_bounds(caret, true, window, cx);
        let font_size = self.tm.font_size;
        let chord = crate::keymap::hint_for(cx, "show-documentation");
        let help = &self.smart.signature.as_ref().expect("open").help;
        let active_sig = help.active_signature.unwrap_or(0) as usize;
        let rows: Vec<AnyElement> = help
            .signatures
            .iter()
            .enumerate()
            .map(|(ix, sig)| {
                let is_active = ix == active_sig;
                let active_param = sig
                    .active_parameter
                    .or(help.active_parameter)
                    .map(|p| p as usize);
                let label_chars: Vec<char> = sig.label.chars().collect();
                let range = active_param
                    .and_then(|p| sig.parameters.as_ref()?.get(p).cloned())
                    .and_then(|param| match param.label {
                        weep_lsp::lsp_types::ParameterLabel::Simple(s) => {
                            let s_chars: Vec<char> = s.chars().collect();
                            label_chars
                                .windows(s_chars.len().max(1))
                                .position(|w| w == s_chars.as_slice())
                                .map(|start| start..start + s_chars.len())
                        }
                        weep_lsp::lsp_types::ParameterLabel::LabelOffsets([s, e]) => {
                            let to_char = |u: u32| {
                                let mut units = 0u32;
                                for (i, c) in label_chars.iter().enumerate() {
                                    if units >= u {
                                        return i;
                                    }
                                    units += c.len_utf16() as u32;
                                }
                                label_chars.len()
                            };
                            Some(to_char(s)..to_char(e))
                        }
                    })
                    .filter(|r| is_active && r.start < r.end && r.end <= label_chars.len());
                let (before, inside, after) = match &range {
                    Some(r) => (
                        label_chars[..r.start].iter().collect::<String>(),
                        label_chars[r.clone()].iter().collect::<String>(),
                        label_chars[r.end..].iter().collect::<String>(),
                    ),
                    None => (sig.label.clone(), String::new(), String::new()),
                };
                div()
                    .h(px(m.signature_row))
                    .flex()
                    .items_center()
                    .px(px(m.smart_popup_pad_x))
                    .font(gpui::font(theme.mono_font.clone()))
                    .text_size(px(font_size))
                    .whitespace_nowrap()
                    .text_color(if is_active {
                        theme.popup_text
                    } else {
                        theme.text_secondary
                    })
                    .child(SharedString::from(before))
                    .when(!inside.is_empty(), |d| {
                        d.child(
                            div()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(theme.parameter_info_match_text)
                                .child(SharedString::from(inside)),
                        )
                    })
                    .child(SharedString::from(after))
                    .into_any_element()
            })
            .collect();
        let header = div()
            .h(px(m.signature_header))
            .flex_shrink_0()
            .flex()
            .items_center()
            .gap(px(m.problems_hint_chord_gap))
            .px(px(m.smart_popup_pad_x))
            .bg(theme.popup_footer_bg)
            .text_color(theme.text_secondary)
            .whitespace_nowrap()
            .child("Documentation")
            .children(chord.map(|c| div().text_color(theme.popup_text).child(c)));
        let height = px(m.signature_header + rows.len() as f32 * m.signature_row + 2.);
        let y = Self::place_above(anchor, height, bounds, lh, px(0.));
        let x = anchor.origin.x.max(px(0.));
        vec![Self::frame(theme, m, point(x, y))
            .max_w(px(m.smart_popup_max_width).min(bounds.size.width - x))
            .overflow_hidden()
            .flex()
            .flex_col()
            .child(header)
            .children(rows)
            .into_any_element()]
    }

    fn render_hover(
        &mut self,
        theme: &Theme,
        m: &Metrics,
        bounds: Bounds<Pixels>,
        lh: Pixels,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let (anchor_offset, at_caret, lines, moved, sized, menu) = {
            let h = self.smart.hover.as_ref().expect("open");
            (
                h.anchor,
                !h.from_mouse,
                h.lines.clone(),
                h.moved,
                h.size,
                h.menu,
            )
        };
        let anchor = self.char_bounds(anchor_offset, at_caret, window, cx);
        let x = anchor.origin.x.max(px(0.));
        let max_w = px(m.smart_popup_max_width).min(bounds.size.width - x);
        let foot = m.icon_size + m.smart_popup_pad_y;
        // The card's own text size (its menu's rows), as a Metrics.
        let zoom = cx
            .global::<AppSettings>()
            .settings
            .weep_editor_documentation_zoom();
        let zoomed = Metrics {
            ui_font_size: m.ui_font_size * zoom,
            smart_popup_line: m.smart_popup_line * zoom,
            ..*m
        };
        let texts = self.card_lines(&lines, theme, &zoomed);
        // Where it opens: by the rows its text will take, more or less.
        let inner = f32::from(max_w) - 2. * m.smart_popup_pad_x;
        let rows = hover_rows(&lines, (inner / (m.ui_font_size * 0.55)) as usize);
        let height = px(
            (rows as f32 * m.smart_popup_line + 2. * m.smart_popup_pad_y + foot + 2.)
                .min(m.smart_popup_max_height),
        );
        let y = Self::place_above(anchor, height, bounds, lh, px(m.completion_gap_y));
        let grip = |grip: HoverGrip| {
            cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                let Some(h) = &this.smart.hover else { return };
                let laid = this.smart.hover_bounds.get().map(|b| b.size);
                this.smart.hover_drag = Some(HoverDrag {
                    grip,
                    from: event.position,
                    moved: h.moved,
                    size: h.size.or(laid).unwrap_or_default(),
                });
                cx.stop_propagation();
            })
        };
        let band = |id: &'static str, cursor: CursorStyle, by: HoverGrip| {
            div()
                .id(id)
                .absolute()
                .cursor(cursor)
                .on_mouse_down(MouseButton::Left, grip(by))
        };
        let hover_bg = theme.problems_weak_tag_bg;
        let button = |id: &'static str, icon: &'static str| {
            div()
                .id(id)
                .p(px(2.))
                .rounded(px(m.popup_radius / 2.))
                .cursor_pointer()
                .hover(move |s| s.bg(hover_bg))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(crate::assets::icon(icon, m.icon_size, theme.text_secondary))
        };
        let laid = self.smart.hover_bounds.clone();
        let card = Self::frame(theme, m, point(x + moved.x, y + moved.y))
            .id("hover-card")
            .on_hover(cx.listener(|this, over: &bool, _, _| {
                this.smart.over_hover = *over;
            }))
            // A press anywhere on it that nothing else takes moves it.
            .on_mouse_down(MouseButton::Left, grip(HoverGrip::Move))
            .map(|d| match sized {
                Some(size) => d.w(size.width).h(size.height),
                None => d.max_w(max_w).max_h(px(m.smart_popup_max_height)),
            })
            .flex()
            .flex_col()
            .child(
                div()
                    .id("hover-text")
                    .flex_1()
                    .min_h(px(0.))
                    .overflow_y_scroll()
                    .px(px(m.smart_popup_pad_x))
                    .pt(px(m.smart_popup_pad_y))
                    .flex()
                    .flex_col()
                    .text_size(px(zoomed.ui_font_size))
                    // A press on its text selects, anywhere else moves.
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, event: &MouseDownEvent, _, cx| {
                            let at = this.hover_place(event.position, true);
                            this.smart.hover_select = at.map(|at| (at, at));
                            this.smart.hover_selecting = at.is_some();
                            if at.is_some() {
                                cx.stop_propagation();
                            }
                            cx.notify();
                        }),
                    )
                    .children(texts),
            )
            .child(
                div()
                    .flex_shrink_0()
                    .flex()
                    .justify_end()
                    .gap(px(m.smart_popup_pad_y / 2.))
                    .px(px(m.smart_popup_pad_x))
                    .pb(px(m.smart_popup_pad_y / 2.))
                    .child(
                        button("hover-edit", "expui/general/edit").on_click(cx.listener(
                            move |this, _, _, cx| {
                                // The IDEs' Edit Source: where it is declared.
                                this.smart.hover = None;
                                cx.emit(EditorEvent::GoToDefinition {
                                    offset: anchor_offset,
                                });
                                cx.notify();
                            },
                        )),
                    )
                    .child(button("hover-more", "expui/general/moreVertical").on_click(
                        cx.listener(|this, _, _, cx| {
                            if let Some(h) = &mut this.smart.hover {
                                h.menu = !h.menu;
                            }
                            cx.notify();
                        }),
                    )),
            )
            .child(
                gpui::canvas(move |bounds, _, _| laid.set(Some(bounds)), |_, _, _, _| {})
                    .absolute()
                    .size_full(),
            )
            .child(
                band(
                    "hover-right",
                    CursorStyle::ResizeLeftRight,
                    HoverGrip::Right,
                )
                .top_0()
                .right_0()
                .bottom(px(2. * HOVER_BAND))
                .w(px(HOVER_BAND)),
            )
            .child(
                band("hover-bottom", CursorStyle::ResizeUpDown, HoverGrip::Bottom)
                    .left_0()
                    .bottom_0()
                    .right(px(2. * HOVER_BAND))
                    .h(px(HOVER_BAND)),
            )
            .child(
                band(
                    "hover-corner",
                    CursorStyle::ResizeUpLeftDownRight,
                    HoverGrip::Corner,
                )
                .right_0()
                .bottom_0()
                .size(px(2. * HOVER_BAND)),
            )
            .when(menu, |d| {
                d.child(self.render_hover_menu(&lines, theme, m, cx))
            });
        vec![card.into_any_element()]
    }

    /// The card's lines as elements, as [`Self::markup_lines`] draws them
    /// but each text laid out where the pointer can find its place
    /// (`hover_texts`), with the selection behind it. The title is no
    /// text of it: a press there moves the card.
    fn card_lines(&mut self, lines: &[Line], theme: &Theme, m: &Metrics) -> Vec<AnyElement> {
        let sel = self.smart.hover_select;
        let texts = self.smart.hover_texts.clone();
        texts.borrow_mut().clear();
        lines
            .iter()
            .enumerate()
            .map(|(ix, line)| {
                if line.separator || line.title {
                    return Self::markup_lines(std::slice::from_ref(line), theme, m)
                        .pop()
                        .expect("a line");
                }
                // A line that is one link: its whole text a run.
                let (text, runs) = match &line.link {
                    Some(url) => {
                        let text = format!("{} ↗", line.text);
                        let run = weep_lsp::markup::Run {
                            range: 0..text.len(),
                            code: false,
                            link: Some(url.clone()),
                        };
                        (text, vec![run])
                    }
                    None if line.text.is_empty() => (" ".to_string(), Vec::new()),
                    None => (line.text.clone(), line.runs.clone()),
                };
                let selected = sel.and_then(|s| card_selected(ix, line.text.len(), s));
                let pieces = card_pieces(text.len(), &runs, selected);
                let highlights = pieces.iter().map(|(range, code, link, selected)| {
                    let background = match (selected, code) {
                        (true, _) => Some(theme.selection_focused),
                        (false, true) => Some(theme.background_primary),
                        (false, false) => None,
                    };
                    let style = gpui::HighlightStyle {
                        color: link.is_some().then_some(theme.link),
                        background_color: background,
                        ..Default::default()
                    };
                    (range.clone(), style)
                });
                let styled =
                    gpui::StyledText::new(SharedString::from(text)).with_highlights(highlights);
                let layout = styled.layout().clone();
                let (ranges, urls): (Vec<_>, Vec<_>) = pieces
                    .iter()
                    .filter_map(|(range, _, link, _)| {
                        Some((range.clone(), runs[(*link)?].link.clone()?))
                    })
                    .unzip();
                let text = if ranges.is_empty() {
                    styled.into_any_element()
                } else {
                    gpui::InteractiveText::new(("hover-runs", ix), styled)
                        .on_click(ranges, move |link, _, cx| {
                            if crate::markdown_preview::openable_url(&urls[link]) {
                                cx.open_url(&urls[link]);
                            }
                        })
                        .into_any_element()
                };
                let texts = texts.clone();
                div()
                    .line_height(px(m.smart_popup_line))
                    .when(line.code, |d| {
                        d.font(gpui::font(theme.mono_font.clone()))
                            .whitespace_nowrap()
                    })
                    .child(text)
                    // Laid out by now: its place is known to the pointer.
                    .child(
                        gpui::canvas(
                            move |_, _, _| texts.borrow_mut().push((ix, layout.clone())),
                            |_, _, _, _| {},
                        )
                        .absolute()
                        .size_0(),
                    )
                    .into_any_element()
            })
            .collect()
    }

    /// The place in the card's text at a window position: with `on` only
    /// on a line of it (a press), else the nearest line's (a drag past an
    /// end).
    fn hover_place(&self, position: Point<Pixels>, on: bool) -> Option<CardPlace> {
        let texts = self.smart.hover_texts.borrow();
        let on_line = |b: &Bounds<Pixels>| b.top() <= position.y && position.y < b.bottom();
        let found = texts
            .iter()
            .find(|(_, l)| on_line(&l.bounds()))
            .or_else(|| {
                if on {
                    return None;
                }
                let far = |l: &gpui::TextLayout| {
                    let b = l.bounds();
                    f32::from((b.top() - position.y).max(position.y - b.bottom()))
                };
                texts.iter().min_by(|a, b| far(&a.1).total_cmp(&far(&b.1)))
            })?;
        let at = found.1.index_for_position(position).unwrap_or_else(|i| i);
        Some((found.0, at))
    }

    /// The text selected in the card, if any.
    pub(super) fn hover_selected_text(&self) -> Option<String> {
        let h = self.smart.hover.as_ref()?;
        let sel = self.smart.hover_select.filter(|s| s.0 != s.1)?;
        Some(card_selection_text(&h.lines, sel)).filter(|t| !t.is_empty())
    }

    /// The card's "⋮" menu, hanging under its right corner: whether the
    /// documentation shows by the pointer alone (`editor.showTooltipOnHover`),
    /// its text's size (`weep.editor.documentationZoom`), the cards shown
    /// before and after, its text or selection copied, its page opened.
    fn render_hover_menu(
        &mut self,
        lines: &[Line],
        theme: &Theme,
        m: &Metrics,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let on_move = self.options.problem_tooltip;
        let zoom = cx
            .global::<AppSettings>()
            .settings
            .weep_editor_documentation_zoom();
        let (at, shown) = (self.smart.hover_at, self.smart.hover_history.len());
        let page = lines.iter().rev().find_map(|l| {
            l.link
                .clone()
                .or(l.runs.iter().rev().find_map(|r| r.link.clone()))
        });
        let selected = self.hover_selected_text();
        let copy = if selected.is_some() {
            "Copy Selection"
        } else {
            "Copy Text"
        };
        let text = selected.unwrap_or_else(|| {
            let all: Vec<&str> = lines.iter().map(|l| l.text.as_str()).collect();
            all.join("\n")
        });
        let hover_bg = theme.problems_weak_tag_bg;
        let dim = theme.text_tertiary;
        let row =
            |id: &'static str, checked: bool, enabled: bool, label: String| {
                div()
                    .id(id)
                    .h(px(m.smart_popup_line + 4.))
                    .px(px(m.smart_popup_pad_x))
                    .flex()
                    .items_center()
                    .gap(px(m.smart_popup_pad_y))
                    .whitespace_nowrap()
                    .map(|d| match enabled {
                        true => d.cursor_pointer().hover(move |s| s.bg(hover_bg)),
                        false => d.text_color(dim),
                    })
                    .child(div().w(px(m.icon_size)).flex_shrink_0().children(
                        checked.then(|| {
                            crate::assets::icon("weep/check", m.icon_size, theme.popup_text)
                        }),
                    ))
                    .child(SharedString::from(label))
            };
        let rule = || {
            div()
                .h(px(1.))
                .my(px(m.smart_popup_pad_y / 2.))
                .bg(theme.popup_separator)
        };
        let close = |this: &mut Self| {
            if let Some(h) = &mut this.smart.hover {
                h.menu = false;
            }
        };
        let set_zoom = |zoom: f32, cx: &mut Context<Self>| {
            crate::settings::set_value(
                "weep.editor.documentationZoom",
                serde_json::json!((f64::from(zoom) * 10.).round() / 10.),
                cx,
            );
            cx.notify();
        };
        // Back and Forward: the card at `to` of those shown.
        let go = |to: usize| {
            move |this: &mut Self, cx: &mut Context<Self>| {
                let Some(lines) = this.smart.hover_history.get(to).cloned() else {
                    return;
                };
                this.smart.hover_at = to;
                this.smart.hover_select = None;
                if let Some(h) = &mut this.smart.hover {
                    h.lines = lines;
                }
                cx.notify();
            }
        };
        let (back, forward) = (at > 0, at + 1 < shown);
        Self::frame(theme, m, point(px(0.), px(0.)))
            .id("hover-menu")
            .left_auto()
            .right_0()
            .top(relative(1.))
            .mt(px(2.))
            .py(px(m.smart_popup_pad_y / 2.))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .flex()
            .flex_col()
            .child(
                row("hover-on-move", on_move, true, "Show on Mouse Move".into()).on_click(
                    cx.listener(move |this, _, _, cx| {
                        close(this);
                        crate::settings::set_value(
                            "editor.showTooltipOnHover",
                            serde_json::json!(!on_move),
                            cx,
                        );
                        cx.notify();
                    }),
                ),
            )
            .child(rule())
            // The size rows leave the menu open: a step at a time.
            .child(
                row(
                    "hover-larger",
                    false,
                    zoom < 2.,
                    "Increase Font Size".into(),
                )
                .on_click(cx.listener(move |_, _, _, cx| set_zoom(card_zoom_step(zoom, true), cx))),
            )
            .child(
                row(
                    "hover-smaller",
                    false,
                    zoom > 0.5,
                    "Decrease Font Size".into(),
                )
                .on_click(
                    cx.listener(move |_, _, _, cx| set_zoom(card_zoom_step(zoom, false), cx)),
                ),
            )
            .child(
                row(
                    "hover-reset-size",
                    false,
                    zoom != 1.,
                    format!("Reset Font Size ({:.0}%)", zoom * 100.),
                )
                .on_click(cx.listener(move |_, _, _, cx| set_zoom(1., cx))),
            )
            .child(rule())
            .child(
                row("hover-back", false, back, "Back".into()).on_click(cx.listener(
                    move |this, _, _, cx| {
                        if back {
                            go(at - 1)(this, cx);
                        }
                    },
                )),
            )
            .child(
                row("hover-forward", false, forward, "Forward".into()).on_click(cx.listener(
                    move |this, _, _, cx| {
                        if forward {
                            go(at + 1)(this, cx);
                        }
                    },
                )),
            )
            .child(rule())
            .child(
                row("hover-copy", false, true, copy.into()).on_click(cx.listener(
                    move |this, _, _, cx| {
                        close(this);
                        cx.write_to_clipboard(ClipboardItem::new_string(text.clone()));
                        cx.notify();
                    },
                )),
            )
            .children(page.map(|url| {
                row("hover-open", false, true, "Open in Browser".into()).on_click(cx.listener(
                    move |this, _, _, cx| {
                        close(this);
                        if crate::markdown_preview::openable_url(&url) {
                            cx.open_url(&url);
                        }
                        cx.notify();
                    },
                ))
            }))
            .into_any_element()
    }

    /// A drag of the documentation card goes on to `position`. Whether
    /// one is under way (the press is then not the text's).
    pub(super) fn drag_hover(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) -> bool {
        // A selection in its text goes on to the place nearest the pointer.
        if self.smart.hover_selecting && self.smart.hover.is_some() {
            if let (Some(at), Some(sel)) = (
                self.hover_place(position, false),
                &mut self.smart.hover_select,
            ) {
                sel.1 = at;
                cx.notify();
            }
            return true;
        }
        let Some(drag) = self.smart.hover_drag else {
            return false;
        };
        let Some(h) = &mut self.smart.hover else {
            self.smart.hover_drag = None;
            return false;
        };
        let by = position - drag.from;
        let (moved, sized) = hover_dragged(
            drag.grip,
            (drag.moved.x.into(), drag.moved.y.into()),
            (drag.size.width.into(), drag.size.height.into()),
            (by.x.into(), by.y.into()),
        );
        h.moved = point(px(moved.0), px(moved.1));
        if drag.grip != HoverGrip::Move {
            h.size = Some(size(px(sized.0), px(sized.1)));
        }
        cx.notify();
        true
    }
}

/// The completion list's first shown row: `top` kept inside the list, and
/// moved just far enough to show `follow`, the selection when it has moved.
pub(crate) fn completion_top(
    top: usize,
    follow: Option<usize>,
    total: usize,
    max_rows: usize,
) -> usize {
    let mut top = top.min(total.saturating_sub(max_rows));
    if let Some(selected) = follow {
        if selected < top {
            top = selected;
        } else if selected >= top + max_rows {
            top = selected + 1 - max_rows;
        }
    }
    top
}

// ---- the tui skin ------------------------------------------------------------------

/// A completion's one-cell mark (`docs/tui-skin.md`): `ƒ` callables, `◇`
/// types, `▪` fields and values, `·` the rest.
fn kind_glyph(kind: Option<CompletionItemKind>, theme: &Theme) -> (&'static str, Hsla) {
    match kind {
        Some(CompletionItemKind::FUNCTION)
        | Some(CompletionItemKind::METHOD)
        | Some(CompletionItemKind::CONSTRUCTOR) => ("ƒ", theme.icon_red),
        Some(CompletionItemKind::STRUCT)
        | Some(CompletionItemKind::CLASS)
        | Some(CompletionItemKind::ENUM)
        | Some(CompletionItemKind::INTERFACE)
        | Some(CompletionItemKind::TYPE_PARAMETER)
        | Some(CompletionItemKind::MODULE) => ("◇", theme.icon_blue),
        Some(CompletionItemKind::FIELD)
        | Some(CompletionItemKind::PROPERTY)
        | Some(CompletionItemKind::VARIABLE)
        | Some(CompletionItemKind::CONSTANT)
        | Some(CompletionItemKind::ENUM_MEMBER) => ("▪", theme.icon_green),
        _ => ("·", theme.text_tertiary),
    }
}

/// A documentation line on the grid: a rule joining the frame, or text.
enum DocLine {
    Rule,
    Text(String, bool),
}

/// Markdown lines as whole rows of `cols` cells: prose wrapped, code cut
/// with `…`, a separator as a rule; no rule first or last, no two in a row.
fn doc_lines(lines: &[Line], cols: usize) -> Vec<DocLine> {
    let mut out: Vec<DocLine> = Vec::new();
    for line in lines {
        if line.separator {
            if !out.is_empty() && !matches!(out.last(), Some(DocLine::Rule)) {
                out.push(DocLine::Rule);
            }
        } else if line.code {
            out.push(DocLine::Text(crate::skin::fit_text(&line.text, cols), true));
        } else {
            out.extend(
                crate::skin::wrap(&line.text, cols)
                    .into_iter()
                    .map(|l| DocLine::Text(l, false)),
            );
        }
    }
    while matches!(out.last(), Some(DocLine::Rule)) {
        out.pop();
    }
    if out.is_empty() {
        out.push(DocLine::Text(String::new(), false));
    }
    out
}

/// A box of documentation: `cols` wide, as many rows as the lines take up
/// to `max_rows` in all, separators as rules joining the frame. Returns
/// the box, its rows and its rules.
fn doc_box(
    lines: &[Line],
    cols: usize,
    max_rows: usize,
    theme: &Theme,
    cell: crate::skin::Cell,
    m: Metrics,
) -> (gpui::Div, usize, Vec<usize>) {
    let inner = cols.saturating_sub(4).max(1);
    let mut doc = doc_lines(lines, inner);
    doc.truncate(max_rows.saturating_sub(2).max(1));
    while matches!(doc.last(), Some(DocLine::Rule)) {
        doc.pop();
    }
    let rows = doc.len() + 2;
    let rules: Vec<usize> = doc
        .iter()
        .enumerate()
        .filter(|(_, l)| matches!(l, DocLine::Rule))
        .map(|(i, _)| i + 1)
        .collect();
    let body = div()
        .flex()
        .flex_col()
        .children(doc.into_iter().map(|line| {
            match line {
                DocLine::Rule => div().h(px(cell.h)).flex_shrink_0(),
                DocLine::Text(text, code) => div()
                    .h(px(cell.h))
                    .flex_shrink_0()
                    .pl(cell.cols(1))
                    .whitespace_nowrap()
                    .text_color(if code {
                        theme.editor_text
                    } else {
                        theme.popup_text
                    })
                    .child(SharedString::from(text)),
            }
        }))
        .into_any_element();
    (
        crate::skin::boxed(
            cell,
            cols,
            rows,
            Vec::new(),
            rules.clone(),
            body,
            theme.popup_bg,
            theme.popup_border,
            theme,
            m,
        ),
        rows,
        rules,
    )
}

impl EditorView {
    /// Completion in the tui skin: a box whose top edge is the row under
    /// the caret's (above it when there's no room), the labels in the
    /// completed word's column; the documentation box beside it shares its
    /// frame column.
    fn render_completion_tui(
        &mut self,
        theme: &Theme,
        m: Metrics,
        bounds: Bounds<Pixels>,
        cell: crate::skin::Cell,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        use crate::list_popup::{tui_row, tui_scrollbar, TuiRow};
        let start = {
            let p = self.smart.completion.as_ref().expect("open");
            self.adjust_range(p.start..p.start, p.version, cx).start
        };
        let anchor = self.char_bounds(start, true, window, cx);
        let all_cols = crate::skin::Cell::fit(bounds.size.width, cell.w);
        let all_rows = crate::skin::Cell::fit(bounds.size.height, cell.h);
        let popup = self.smart.completion.as_mut().expect("open");
        let max_rows = COMPLETION_MAX_ROWS;
        let shown = popup.filtered.len().min(max_rows);
        let total = popup.filtered.len();
        // Whole rows: the selection is revealed when it moves, and the wheel
        // turns the list by rows without moving it.
        popup.tui_scroll.follow(popup.selected, total, shown);
        let top = popup.tui_scroll.top;
        let selected = popup.selected;
        // Wide enough for the widest row shown, within Fleet's width.
        let rows_data: Vec<(TuiRow, usize)> = popup
            .filtered
            .iter()
            .enumerate()
            .skip(top)
            .take(max_rows)
            .map(|(row_ix, f)| {
                let item = &popup.candidates[f.ix].item;
                let label_detail = item
                    .label_details
                    .as_ref()
                    .and_then(|d| d.detail.clone())
                    .unwrap_or_default();
                let description = item
                    .label_details
                    .as_ref()
                    .and_then(|d| d.description.clone())
                    .or_else(|| item.detail.clone());
                let title = format!("{}{label_detail}", item.label);
                let offsets: Vec<usize> = item.label.char_indices().map(|(b, _)| b).collect();
                let highlights = f
                    .positions
                    .iter()
                    .filter_map(|p| {
                        let b = *offsets.get(*p)?;
                        let c = item.label[b..].chars().next()?;
                        Some(b..b + c.len_utf8())
                    })
                    .collect();
                let mut row = TuiRow::text(title);
                row.glyph = Some(match colour_of(item) {
                    Some(colour) => ("■", crate::theme::to_hsla(colour)),
                    None => kind_glyph(item.kind, theme),
                });
                row.highlights = highlights;
                row.right = description.map(|d| d.lines().next().unwrap_or("").to_string().into());
                (row, row_ix)
            })
            .collect();
        let want = rows_data
            .iter()
            .map(|(r, _)| {
                5 + crate::skin::Cell::text_cols(&r.title)
                    + r.right
                        .as_ref()
                        .map_or(0, |d| 2 + crate::skin::Cell::text_cols(d))
            })
            .max()
            .unwrap_or(10);
        let cap = ((m.completion_width / cell.w).round() as usize).max(24);
        let cols = (want + 2).clamp(20, cap).min(all_cols.max(4));
        let rows = shown + 2;
        // The labels sit in the word's column: the frame, a margin, the
        // glyph and a space come before them.
        let fit_x =
            |x: Pixels, cols: usize| x.min(cell.cols(all_cols.saturating_sub(cols))).max(px(0.));
        let mut x = fit_x(anchor.origin.x - cell.cols(4), cols);
        let mut y = anchor.origin.y + px(cell.h);
        if y + cell.rows(rows) > bounds.size.height && anchor.origin.y >= cell.rows(rows) {
            y = anchor.origin.y - cell.rows(rows);
        }
        let docs_cols = ((m.completion_docs_width / cell.w).round() as usize).max(20);
        let docs_x = if !popup.docs_shown {
            None
        } else if x + cell.cols(cols + docs_cols - 1) <= cell.cols(all_cols) {
            Some(x + cell.cols(cols - 1))
        } else if x >= cell.cols(docs_cols - 1) {
            Some(x - cell.cols(docs_cols - 1))
        } else {
            x = fit_x(
                cell.cols(all_cols.saturating_sub(cols + docs_cols - 1)),
                cols,
            );
            Some(x + cell.cols(cols - 1))
        };
        let docs = popup.docs.clone();
        let rows_el: Vec<AnyElement> = rows_data
            .into_iter()
            .map(|(row, row_ix)| {
                tui_row(
                    ElementId::NamedInteger("completion-row".into(), row_ix as u64),
                    row,
                    cols - 2,
                    row_ix == selected,
                    cell,
                    theme,
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    if let Some(p) = this.smart.completion.as_mut() {
                        p.selected = row_ix;
                    }
                    this.accept_completion(cx);
                }))
                .into_any_element()
            })
            .collect();
        let body = div()
            .id("completion-rows")
            .size_full()
            .flex()
            .flex_col()
            .on_scroll(cx.listener(move |this, e, _, cx| {
                cx.stop_propagation();
                if let Some(p) = this.smart.completion.as_mut() {
                    if p.tui_scroll.wheel(e, cell, total, shown) {
                        cx.notify();
                    }
                }
            }))
            .children(rows_el)
            .into_any_element();
        let completion = div()
            .absolute()
            .left(x)
            .top(y)
            .occlude()
            .child(
                crate::skin::boxed(
                    cell,
                    cols,
                    rows,
                    Vec::new(),
                    Vec::new(),
                    body,
                    theme.popup_bg,
                    theme.popup_border,
                    theme,
                    m,
                )
                .child(tui_scrollbar(
                    cell,
                    cols - 1,
                    1,
                    rows - 1,
                    top,
                    shown,
                    total,
                    theme,
                    m,
                )),
            )
            .into_any_element();
        let mut out = Vec::new();
        if let (Some(docs_x), Some(docs)) = (docs_x, docs) {
            let lines = if docs.is_empty() {
                vec![Line {
                    text: "No documentation".into(),
                    ..Line::default()
                }]
            } else {
                docs
            };
            let max = ((m.smart_popup_max_height / cell.h).round() as usize)
                .min(all_rows)
                .max(3);
            let (docs_box, docs_rows, docs_rules) = doc_box(&lines, docs_cols, max, theme, cell, m);
            let docs_y = y
                .min(cell.rows(all_rows.saturating_sub(docs_rows)))
                .max(px(0.));
            // The documentation goes under the completion box, which keeps
            // its frame column (and the scroll bar on it) whole; the
            // documentation's corners and rules there are drawn again on its
            // side of the line, so its edges join that line (`┤`, `├`).
            out.push(
                div()
                    .absolute()
                    .left(docs_x)
                    .top(docs_y)
                    .occlude()
                    .child(docs_box)
                    .into_any_element(),
            );
            out.push(completion);
            let left = docs_x < x;
            let shared = if left { x } else { x + cell.cols(cols - 1) };
            let (top, bottom) = (y, y + cell.rows(rows));
            let color = theme.popup_border;
            out.push(
                gpui::canvas(
                    |_, _, _| (),
                    move |bounds: Bounds<Pixels>, _, window, _| {
                        let docs_origin = bounds.origin + point(docs_x, docs_y);
                        let half = px(cell.w / 2.);
                        let t = px(crate::skin::stroke(window, &m));
                        let line = bounds.origin.x + shared + half;
                        let (x0, x1) = if left {
                            (line - half, line - t)
                        } else {
                            (line + t, line + half)
                        };
                        let clip = Bounds::from_corners(
                            point(x0, bounds.origin.y + top),
                            point(x1, bounds.origin.y + bottom),
                        );
                        window.with_content_mask(Some(gpui::ContentMask { bounds: clip }), |w| {
                            crate::skin::paint_frame(
                                w,
                                docs_origin,
                                cell,
                                docs_cols,
                                docs_rows,
                                &docs_rules,
                                color,
                                &m,
                            );
                        });
                    },
                )
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .into_any_element(),
            );
        } else {
            out.push(completion);
        }
        out
    }

    /// Parameter info in the tui skin: a box of one row per signature whose
    /// bottom edge is the row above the caret's, the current parameter bold
    /// in `parameterInfo.match.text`.
    fn render_signature_tui(
        &mut self,
        theme: &Theme,
        m: Metrics,
        bounds: Bounds<Pixels>,
        cell: crate::skin::Cell,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let caret = self.caret(cx);
        let anchor = self.char_bounds(caret, true, window, cx);
        let all_cols = crate::skin::Cell::fit(bounds.size.width, cell.w);
        let help = &self.smart.signature.as_ref().expect("open").help;
        let active_sig = help.active_signature.unwrap_or(0) as usize;
        let mut widest = 0;
        let rows_el: Vec<AnyElement> = help
            .signatures
            .iter()
            .enumerate()
            .map(|(ix, sig)| {
                let is_active = ix == active_sig;
                let label: Vec<char> = sig.label.chars().collect();
                widest = widest.max(label.len());
                let active_param = sig
                    .active_parameter
                    .or(help.active_parameter)
                    .map(|p| p as usize);
                let range = active_param
                    .and_then(|p| sig.parameters.as_ref()?.get(p).cloned())
                    .and_then(|param| match param.label {
                        weep_lsp::lsp_types::ParameterLabel::Simple(s) => {
                            let s: Vec<char> = s.chars().collect();
                            label
                                .windows(s.len().max(1))
                                .position(|w| w == s.as_slice())
                                .map(|start| start..start + s.len())
                        }
                        weep_lsp::lsp_types::ParameterLabel::LabelOffsets([s, e]) => {
                            let to_char = |u: u32| {
                                let mut units = 0u32;
                                for (i, c) in label.iter().enumerate() {
                                    if units >= u {
                                        return i;
                                    }
                                    units += c.len_utf16() as u32;
                                }
                                label.len()
                            };
                            Some(to_char(s)..to_char(e))
                        }
                    })
                    .filter(|r| is_active && r.start < r.end && r.end <= label.len());
                let (before, inside, after): (String, String, String) = match &range {
                    Some(r) => (
                        label[..r.start].iter().collect(),
                        label[r.clone()].iter().collect(),
                        label[r.end..].iter().collect(),
                    ),
                    None => (sig.label.clone(), String::new(), String::new()),
                };
                div()
                    .h(px(cell.h))
                    .flex_shrink_0()
                    .flex()
                    .pl(cell.cols(1))
                    .whitespace_nowrap()
                    .text_color(if is_active {
                        theme.popup_text
                    } else {
                        theme.text_secondary
                    })
                    .child(SharedString::from(before))
                    .when(!inside.is_empty(), |d| {
                        d.child(
                            div()
                                .font_weight(FontWeight::BOLD)
                                .text_color(theme.parameter_info_match_text)
                                .child(SharedString::from(inside)),
                        )
                    })
                    .child(SharedString::from(after))
                    .into_any_element()
            })
            .collect();
        let rows = rows_el.len() + 2;
        let cols = (widest + 4).min(all_cols.max(4));
        let x = (anchor.origin.x - cell.cols(2))
            .min(cell.cols(all_cols.saturating_sub(cols)))
            .max(px(0.));
        let mut y = anchor.origin.y - cell.rows(rows);
        if y < px(0.) {
            y = anchor.origin.y + px(cell.h);
        }
        let body = div().flex().flex_col().children(rows_el).into_any_element();
        vec![div()
            .absolute()
            .left(x)
            .top(y)
            .occlude()
            .child(crate::skin::boxed(
                cell,
                cols,
                rows,
                Vec::new(),
                Vec::new(),
                body,
                theme.popup_bg,
                theme.popup_border,
                theme,
                m,
            ))
            .into_any_element()]
    }

    /// The documentation popup in the tui skin: a box over the symbol's
    /// row (under it when there's no room), the Markdown as plain lines.
    fn render_hover_tui(
        &mut self,
        theme: &Theme,
        m: Metrics,
        bounds: Bounds<Pixels>,
        cell: crate::skin::Cell,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let (anchor_offset, at_caret, lines) = {
            let h = self.smart.hover.as_ref().expect("open");
            (h.anchor, !h.from_mouse, h.lines.clone())
        };
        let anchor = self.char_bounds(anchor_offset, at_caret, window, cx);
        let all_cols = crate::skin::Cell::fit(bounds.size.width, cell.w);
        let all_rows = crate::skin::Cell::fit(bounds.size.height, cell.h);
        let cap = ((m.smart_popup_max_width / cell.w).round() as usize).max(20);
        let widest = lines
            .iter()
            .map(|l| crate::skin::Cell::text_cols(&l.text))
            .max()
            .unwrap_or(0);
        let cols = (widest + 4).clamp(12, cap).min(all_cols.max(4));
        let above = crate::skin::Cell::fit(anchor.origin.y, cell.h);
        let below = all_rows.saturating_sub(above + 1);
        let max = ((m.smart_popup_max_height / cell.h).round() as usize).max(3);
        let room = if above >= 3 { above } else { below };
        let (doc, rows, _) = doc_box(&lines, cols, max.min(room.max(3)), theme, cell, m);
        let x = (anchor.origin.x - cell.cols(2))
            .min(cell.cols(all_cols.saturating_sub(cols)))
            .max(px(0.));
        let y = if above >= rows {
            anchor.origin.y - cell.rows(rows)
        } else {
            anchor.origin.y + px(cell.h)
        };
        vec![div()
            .absolute()
            .left(x)
            .top(y)
            .occlude()
            .child(doc)
            .into_any_element()]
    }
}

fn p_label(c: &Candidate) -> String {
    c.item.label.clone()
}

#[cfg(test)]
mod hover_card_tests {
    use super::*;

    #[test]
    fn closing_popups_rejects_a_late_answer_for_the_hovered_word() {
        let mut state = SmartState {
            pointer_offset: Some(23),
            ..Default::default()
        };
        let word = 21..26;
        assert!(state.still_hovering(21, Some(&word)));
        state.close_popups();
        assert!(!state.still_hovering(21, Some(&word)));
        assert!(!state.still_hovering(23, None));
    }

    #[test]
    fn a_card_is_moved_whole_or_by_an_edge_down_to_its_least() {
        let (moved, size) = ((10., 20.), (400., 300.));
        let drag = |grip, by| hover_dragged(grip, moved, size, by);
        assert_eq!(drag(HoverGrip::Move, (-30., 5.)), ((-20., 25.), size));
        assert_eq!(drag(HoverGrip::Right, (50., 80.)), (moved, (450., 300.)));
        assert_eq!(drag(HoverGrip::Bottom, (50., -80.)), (moved, (400., 220.)));
        assert_eq!(drag(HoverGrip::Corner, (-100., 40.)), (moved, (300., 340.)));
        // Never under the least.
        assert_eq!(drag(HoverGrip::Corner, (-900., -900.)), (moved, HOVER_MIN));
    }

    #[test]
    fn a_selection_in_a_card_is_its_lines_parts() {
        let line = |text: &str| Line {
            text: text.into(),
            ..Line::default()
        };
        let lines = [line("first line"), line(""), line("third ↗ one")];
        let sel = ((0, 6), (2, 5));
        assert_eq!(card_selected(0, 10, sel), Some(6..10));
        assert_eq!(card_selected(1, 0, sel), Some(0..0));
        assert_eq!(card_selected(2, 13, sel), Some(0..5));
        assert_eq!(card_selected(3, 4, sel), None);
        // Backwards is the same; nothing selected is nothing.
        assert_eq!(card_selected(0, 10, (sel.1, sel.0)), Some(6..10));
        assert_eq!(card_selected(0, 10, ((0, 3), (0, 3))), None);
        assert_eq!(card_selection_text(&lines, sel), "line\n\nthird");
        assert_eq!(card_selection_text(&lines, (sel.1, sel.0)), "line\n\nthird");
        // A byte inside a char is taken back to its start.
        assert_eq!(card_selection_text(&lines, ((2, 0), (2, 8))), "third ");
        assert_eq!(card_selection_text(&lines, ((0, 0), (0, 5))), "first");
    }

    #[test]
    fn a_lines_pieces_lay_the_selection_over_its_runs() {
        use weep_lsp::markup::Run;
        let runs = [
            Run {
                range: 4..8,
                code: true,
                link: None,
            },
            Run {
                range: 12..18,
                code: false,
                link: Some("https://x".into()),
            },
        ];
        assert_eq!(
            card_pieces(20, &runs, Some(6..14)),
            vec![
                (4..6, true, None, false),
                (6..8, true, None, true),
                (8..12, false, None, true),
                (12..14, false, Some(1), true),
                (14..18, false, Some(1), false),
            ]
        );
        assert_eq!(card_pieces(20, &[], None), vec![]);
        assert_eq!(
            card_pieces(5, &[], Some(0..5)),
            vec![(0..5, false, None, true)]
        );
    }

    #[test]
    fn the_cards_text_size_steps_by_tenths_between_half_and_twice() {
        assert_eq!(card_zoom_step(1., true), 1.1);
        assert_eq!(card_zoom_step(1.1, false), 1.);
        assert_eq!(card_zoom_step(2., true), 2.);
        assert_eq!(card_zoom_step(0.5, false), 0.5);
    }

    #[test]
    fn a_cards_rows_are_its_wrapped_prose() {
        let line = |text: &str, code: bool, separator: bool| Line {
            text: text.into(),
            code,
            separator,
            ..Line::default()
        };
        let lines = [
            line("h1", false, false),
            line("", false, true),
            line(&"x".repeat(95), false, false),
            line(&"y".repeat(95), true, false),
            line("", false, false),
        ];
        assert_eq!(hover_rows(&lines, 40), 1 + 1 + 3 + 1 + 1);
        assert_eq!(hover_rows(&lines, 0), 2 + 1 + 95 + 1 + 1);
    }
}

#[cfg(test)]
mod nav_chain_tests {
    use weep_syntax::{symbol_chain, Language, SyntaxTree};
    use weep_text::Buffer;

    /// The crumbs with the caret on the first `caret` of `text`.
    fn chain(text: &str, caret: &str) -> String {
        // A CRLF is an LF in the buffer, whose text is what gets parsed.
        let buffer = Buffer::new(text);
        let text = &buffer.text();
        let tree = SyntaxTree::parse(Language::Rust, text).unwrap();
        let row = buffer.byte_to_row(text.find(caret).unwrap());
        let (folds, symbols) = (tree.folds(text), tree.symbols(text));
        symbol_chain(&folds, &symbols, row, |byte| buffer.byte_to_row(byte)).join(" > ")
    }

    #[test]
    fn a_row_is_one_the_editor_shows() {
        // Every character that ends a rope row and no tree-sitter row.
        for c in ["\r", "\u{b}", "\u{c}", "\u{85}", "\u{2028}", "\u{2029}"] {
            for (text, caret, names) in [
                ("^struct A;|struct B;|", "A", "A"),
                ("^struct A;|struct B;|", "B", "B"),
                ("struct A;^struct B;|", "B", "B"),
                ("fn aaa() {}^fn bbb() {}|", "bbb", "bbb"),
                ("mod m {|}^mod b {}|", "b {", "b"),
                // Without an LF there is no fold, and so no `m`.
                ("mod m {^fn a() {}^fn b() {}^}|", "a()", "a"),
                ("mod m {^fn a() {}^fn b() {}^}|", "b()", "b"),
                ("mod m {^ fn x() {}^}|", "x", "x"),
                ("mod a {}^mod b {| fn x() {}|}|", "x", "b > x"),
                ("/* \u{1F600} */^mod b {|^ fn x() {| 1;| }|}|", "1", "b > x"),
                ("^/*|^*/^struct A {|a: u8|}|", "a:", "A > a"),
            ] {
                for lf in ["\n", "\r\n"] {
                    // A CR before an LF is part of it, not a row of its own.
                    let text = text.replace('^', c).replace('|', lf);
                    if !text.contains("\r\r\n") {
                        assert_eq!(chain(&text, caret), names, "{text:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn fixes_belong_to_a_problem_not_to_its_index() {
        use super::FixKey;
        use crate::document::{Problem, Severity};
        use std::ops::Range;
        let problem = |range: Range<usize>, message: &str| Problem {
            range,
            message: message.into(),
            severity: Severity::Warning,
            unused: false,
            deprecated: false,
            diagnostic: None,
        };
        let before = [
            problem(10..14, "itoa is outdated"),
            problem(30..36, "semver is outdated"),
        ];
        // The first fixed: the second is now the first.
        let after = [problem(31..37, "semver is outdated")];
        assert_ne!(FixKey::of(&before, 0), FixKey::of(&after, 0));
        assert_eq!(FixKey::of(&before, 0), FixKey::of(&before, 0));
        // The same words elsewhere: its fixes' edits are for the old place.
        let moved = [problem(12..16, "itoa is outdated")];
        assert_ne!(FixKey::of(&before, 0), FixKey::of(&moved, 0));
        assert_eq!(FixKey::of(&after, 1), None);
    }

    fn problem(range: std::ops::Range<usize>, message: &str) -> crate::document::Problem {
        crate::document::Problem {
            range,
            message: message.into(),
            severity: crate::document::Severity::Warning,
            unused: false,
            deprecated: false,
            diagnostic: None,
        }
    }

    fn fix(server: usize, title: &str) -> super::Fix {
        use weep_lsp::lsp_types as lsp;
        super::Fix {
            server,
            asked: weep_lsp::stale::Versions::default().moment(),
            action: lsp::CodeActionOrCommand::Command(lsp::Command {
                title: title.into(),
                command: title.into(),
                arguments: None,
            }),
        }
    }

    fn title(fix: &super::Fix) -> &str {
        match &fix.action {
            weep_lsp::lsp_types::CodeActionOrCommand::Command(c) => &c.title,
            weep_lsp::lsp_types::CodeActionOrCommand::CodeAction(a) => &a.title,
        }
    }

    #[test]
    fn a_problems_fixes_are_taken_only_for_that_problem() {
        use super::{FixKey, ProblemFixes};
        let before = [problem(10..14, "unused"), problem(30..36, "missing")];
        let a = FixKey::of(&before, 0).unwrap();
        let b = FixKey::of(&before, 1).unwrap();
        let mut fixes = ProblemFixes::default();
        assert_eq!(fixes.want(vec![a.clone()]), vec![a.clone()]);
        // Asked once: not again while it stays wanted.
        assert!(fixes.want(vec![a.clone()]).is_empty());
        // An answer for a problem not asked about is dropped.
        assert!(!fixes.answer(b.clone(), vec!["B".into()], vec![fix(0, "B")], &before));
        assert!(fixes.answer(a.clone(), vec!["A".into()], vec![fix(1, "A")], &before));
        assert_eq!(fixes.titles(0), Some(&vec!["A".to_string()]));
        let (_, got) = fixes.fix(0, 0, &before).unwrap();
        assert_eq!((got.server, title(&got)), (1, "A"));
        assert!(fixes.fix(0, 1, &before).is_none());
        // The first problem fixed: index 0 now names the second, and the
        // first's fixes are not applied to it.
        let after = [problem(31..37, "missing")];
        assert!(fixes.fix(0, 0, &after).is_none());
    }

    #[test]
    fn all_fixes_keeps_the_action_when_its_hover_card_closes() {
        use super::{FixKey, SmartState};
        use crate::editor::quick_fixes::{FixAnchor, FixSource, QuickFixPopup};

        let mut smart = SmartState::default();
        let problems = [problem(3..7, "missing")];
        let key = FixKey::of(&problems, 0).unwrap();
        assert_eq!(
            smart.sync_fixes(&problems, None, Some(0)),
            std::slice::from_ref(&key)
        );
        smart.fixes.answer(
            key,
            vec!["Create".into()],
            vec![fix(0, "Create")],
            &problems,
        );
        smart.quick_fixes = QuickFixPopup::new(
            None,
            vec![("Create".into(), true)],
            FixAnchor::Char(3),
            FixSource::Problem(0),
        );
        assert!(smart.sync_fixes(&problems, None, None).is_empty());
        assert!(smart.fixes.fix(0, 0, &problems).is_some());
        assert!(smart.sync_fixes(&problems, Some(0), Some(0)).is_empty());
        smart.sync_fixes(&[problem(3..7, "other")], None, None);
        assert!(smart.quick_fixes.is_none());
        assert!(smart.fixes.titles(0).is_none());
    }

    #[test]
    fn confirming_a_fix_keeps_the_chosen_command_until_dispatch() {
        use super::{EditorEvent, FixKey, ProblemFixes};
        let problems = [problem(3..7, "missing")];
        let key = FixKey::of(&problems, 0).unwrap();
        let mut fixes = ProblemFixes::default();
        fixes.want(vec![key.clone()]);
        fixes.answer(
            key,
            vec!["Create".into()],
            vec![fix(3, "Create")],
            &problems,
        );
        assert!(fixes.selection(0, 0, &[problem(3..7, "moved")]).is_none());
        let Some(EditorEvent::ApplyQuickFix(action)) = fixes.selection(0, 0, &problems) else {
            panic!("no command");
        };
        fixes.want(Vec::new());
        assert_eq!((action.server, title(&action)), (3, "Create"));
    }

    #[test]
    fn an_answer_arriving_after_the_problems_changed_is_dropped() {
        use super::{FixKey, ProblemFixes};
        let before = [problem(10..14, "unused")];
        let key = FixKey::of(&before, 0).unwrap();
        let mut fixes = ProblemFixes::default();
        fixes.want(vec![key.clone()]);
        // An edit moved the problem before the server answered.
        let moved = [problem(12..16, "unused")];
        assert!(!fixes.answer(key.clone(), vec!["A".into()], vec![fix(0, "A")], &moved));
        assert_eq!(fixes.titles(0), None);
        // No longer wanted: its answer goes, and a late one is not taken.
        assert!(fixes.answer(key.clone(), vec!["A".into()], vec![fix(0, "A")], &before));
        fixes.want(Vec::new());
        assert_eq!(fixes.titles(0), None);
        assert!(!fixes.answer(key, vec!["A".into()], vec![fix(0, "A")], &before));
    }

    #[test]
    fn a_resolved_fix_goes_back_only_into_its_answer() {
        use super::{FixKey, ProblemFixes};
        let problems = [problem(10..14, "unused")];
        let key = FixKey::of(&problems, 0).unwrap();
        let mut fixes = ProblemFixes::default();
        fixes.want(vec![key.clone()]);
        fixes.answer(key.clone(), vec!["A".into()], vec![fix(0, "A")], &problems);
        let (stamp, _) = fixes.fix(0, 0, &problems).unwrap();
        // Asked again (the card closed and opened) before the resolve came.
        fixes.want(Vec::new());
        fixes.want(vec![key.clone()]);
        fixes.answer(key, vec!["B".into()], vec![fix(0, "B")], &problems);
        assert!(!fixes.resolved(&stamp, 0, fix(0, "A resolved")));
        let (stamp, got) = fixes.fix(0, 0, &problems).unwrap();
        assert_eq!(title(&got), "B");
        assert!(!fixes.resolved(&stamp, 1, fix(0, "no such row")));
        assert!(fixes.resolved(&stamp, 0, fix(0, "B resolved")));
        assert_eq!(title(&fixes.fix(0, 0, &problems).unwrap().1), "B resolved");
    }

    #[test]
    fn completion_docs_go_to_the_popup_and_item_asked() {
        use super::docs_fit;
        assert!(docs_fit(Some((3, 5)), 3, 5));
        // Another item selected, another popup opened, or none open.
        assert!(!docs_fit(Some((3, 6)), 3, 5));
        assert!(!docs_fit(Some((4, 5)), 3, 5));
        assert!(!docs_fit(None, 3, 5));
    }

    #[test]
    fn two_symbols_on_a_row_show_the_first() {
        assert_eq!(chain("struct A; struct B;\n", "B"), "A");
        assert_eq!(chain("struct A;\rstruct B;\rstruct C;", "C"), "C");
    }
}

#[cfg(test)]
mod colour_item_tests {
    use super::colour_of;
    use weep_lsp::lsp_types::{CompletionItem, CompletionItemKind, Documentation};
    use weep_theme::Color;

    fn item(kind: CompletionItemKind, documentation: &str) -> CompletionItem {
        CompletionItem {
            label: "bg-red-500".into(),
            kind: Some(kind),
            documentation: Some(Documentation::String(documentation.into())),
            ..Default::default()
        }
    }

    #[test]
    fn a_colour_item_shows_the_colour_its_documentation_names() {
        // Tailwind's server, version 4 and version 3.
        let c = CompletionItemKind::COLOR;
        assert_eq!(
            colour_of(&item(c, "#fb2c36")),
            Some(Color::rgb(0xfb, 0x2c, 0x36))
        );
        assert_eq!(
            colour_of(&item(c, "#ef4444")),
            Some(Color::rgb(0xef, 0x44, 0x44))
        );
        assert_eq!(colour_of(&item(c, "#f00")), Some(Color::rgb(0xff, 0, 0)));
        assert_eq!(colour_of(&item(c, "#00000080")).map(|c| c.a), Some(0x80));
        // `transparent`, `currentColor`, a word: no swatch.
        for none in ["transparent", "currentColor", "", "#12345", "red"] {
            assert_eq!(colour_of(&item(c, none)), None, "{none}");
        }
        // Only a colour item.
        assert_eq!(
            colour_of(&item(CompletionItemKind::CONSTANT, "#fb2c36")),
            None
        );
    }
}

#[cfg(test)]
mod completion_tests {
    use super::*;

    #[test]
    fn automatic_snippets_need_a_word_in_code() {
        let settings = weep_settings::Settings::parse("{}").unwrap();
        for (src, code) in [
            ("|", false),
            ("// TODO: test|", false),
            ("/// Задание test|", false),
            ("/* test| */", false),
            ("let msg = \"test|\";", false),
            ("let url = \"https://\"; test|", true),
            ("/* note */ test|", true),
            ("test |", false),
            ("test|", true),
        ] {
            let at = src.split_once('|').unwrap().0.chars().count();
            let text = src.replace('|', "");
            let mut doc = Document::new(Some("sample.rs".into()), &text, &settings);
            let line = 0..text.len();
            doc.spans_in(std::slice::from_ref(&line));
            assert_eq!(auto_snippet(&doc, at), code, "{src}");
        }
    }

    fn long_list() -> CompletionPopup {
        CompletionPopup {
            filtered: (0..20)
                .map(|ix| Filtered {
                    ix,
                    score: 0,
                    positions: Vec::new(),
                })
                .collect(),
            ..Default::default()
        }
    }

    fn cell_at(y: f32) -> Bounds<Pixels> {
        Bounds::new(point(px(0.), px(y)), size(px(10.), px(30.)))
    }

    #[test]
    fn zoom_changes_the_row_height_but_not_the_row_limit() {
        for zoom in [0.8, 1., 1.5, 2.] {
            let page = long_list()
                .page(cell_at(0.), px(1200.), &Metrics::at(zoom))
                .unwrap();
            assert_eq!(page.rows, 10);
        }
    }

    #[test]
    fn completion_fits_whole_rows_on_the_larger_side_of_a_short_pane() {
        let m = Metrics::at(1.5);
        for y in [100., 230.] {
            let page = long_list().page(cell_at(y), px(360.), &m).unwrap();
            assert_eq!(page.rows, 5);
            assert!(page.y >= px(0.) && page.y + page.height <= px(360.));
            assert!(page.y >= px(y + 30.) || page.y + page.height <= px(y));
        }
    }

    #[test]
    fn a_scrolled_away_anchor_or_no_space_for_a_row_dismisses_completion() {
        for y in [-30., 360.] {
            assert!(long_list()
                .page(cell_at(y), px(360.), &Metrics::at(1.))
                .is_none());
        }
        assert!(long_list()
            .page(cell_at(0.), px(40.), &Metrics::at(1.))
            .is_none());
    }

    #[test]
    fn a_shorter_page_reveals_the_current_selection_once() {
        let mut popup = long_list();
        popup.selected = 9;
        let m = Metrics::at(1.);
        popup.page(cell_at(0.), px(600.), &m).unwrap();
        assert_eq!(popup.scroll_top, 0);
        let page = popup.page(cell_at(0.), px(140.), &m).unwrap();
        assert_eq!(page.rows, 4);
        assert_eq!(popup.scroll_top + page.rows, 10);
        popup.scroll_top = 2;
        popup.page(cell_at(0.), px(140.), &m).unwrap();
        assert_eq!(popup.scroll_top, 2);
    }

    #[test]
    fn page_keys_move_one_visible_page_and_only_arrows_wrap() {
        let mut popup = long_list();
        let m = Metrics::at(1.5);
        popup.page(cell_at(100.), px(360.), &m).unwrap();
        assert_eq!(popup.next_selection(Move::PageDown), Some(5));
        popup.selected = 9;
        assert_eq!(popup.next_selection(Move::PageUp), Some(4));
        popup.selected = 0;
        popup.page(cell_at(0.), px(90.), &m).unwrap();
        assert_eq!(popup.next_selection(Move::PageUp), Some(0));
        assert_eq!(popup.next_selection(Move::Up), Some(19));
    }

    #[test]
    fn no_matching_completion_leaves_the_keys_to_the_editor() {
        for is_incomplete in [false, true] {
            let mut smart = SmartState {
                completion: Some(CompletionPopup {
                    candidates: vec![Candidate {
                        item: CompletionItem::new_simple("function".into(), "fn".into()),
                        server: None,
                        replace: None,
                        additional: Vec::new(),
                    }],
                    is_incomplete,
                    ..Default::default()
                }),
                ..Default::default()
            };
            assert!(!smart.any_popup());
            smart.completion.as_mut().unwrap().filtered.push(Filtered {
                ix: 0,
                score: 1,
                positions: vec![0],
            });
            assert!(smart.any_popup());
            smart.completion.as_mut().unwrap().filtered.clear();
            smart.clear_empty_completion();
            assert!(!smart.any_popup());
            assert_eq!(smart.completion.is_some(), is_incomplete);
        }
    }

    #[test]
    fn the_rows_follow_a_moved_selection_and_stay_where_they_were_scrolled() {
        // Twenty items in eight rows: the selection moving past the last row pulls the rows.
        assert_eq!(completion_top(0, Some(3), 20, 8), 0);
        assert_eq!(completion_top(0, Some(8), 20, 8), 1);
        assert_eq!(completion_top(6, Some(2), 20, 8), 2);
        // Scrolled by the wheel or the bar, the selection out of view: they stay.
        assert_eq!(completion_top(9, None, 20, 8), 9);
        // Never past the last page, nor anywhere in a list that fits.
        assert_eq!(completion_top(40, None, 20, 8), 12);
        assert_eq!(completion_top(3, None, 5, 8), 0);
        assert_eq!(completion_top(3, Some(4), 5, 8), 0);
    }
}
