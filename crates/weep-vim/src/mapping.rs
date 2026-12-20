//! Key mappings, Vim's `map.txt`: `:map` and its kin per mode, what the
//! keys typed become before a command sees them. The keys wait in a view's
//! typeahead while they are the start of some mapping; a whole mapping
//! that is also the start of a longer one waits `timeoutlen` (the app's
//! timer, [`Effect::Timeout`]); keys that stop matching go on unmapped. A
//! `noremap`'s right side is not mapped again, a `map`'s is, up to Vim's
//! limit (E223). `<Action>(id)` in a right side is IdeaVim's: the action
//! runs at that point of the keys.

use crate::engine::*;
use crate::key::{parse_keys, Key, KeyCode};
use crate::normal::{parse, Motion, Parse, Target, What};

/// The modes a mapping is for (Vim's `n`, `x`, `s`, `o`, `i`, `c`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum MapMode {
    Normal,
    Visual,
    Select,
    OpPending,
    Insert,
    CmdLine,
}

impl MapMode {
    fn of(letter: char) -> Option<MapMode> {
        Some(match letter {
            'n' => MapMode::Normal,
            'x' => MapMode::Visual,
            's' => MapMode::Select,
            'o' => MapMode::OpPending,
            'i' => MapMode::Insert,
            'c' => MapMode::CmdLine,
            _ => return None,
        })
    }
}

/// One step of a mapping's right side.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum MapItem {
    Key(Key),
    /// `<Action>(id)`.
    Action(String),
}

#[derive(Clone, Debug)]
pub(crate) struct Mapping {
    pub lhs: Vec<Key>,
    /// Empty for `<Nop>`.
    pub rhs: Vec<MapItem>,
    pub noremap: bool,
    /// `<nowait>`: runs at once though a longer mapping starts with it.
    pub nowait: bool,
}

/// Every mode's mappings, and the leaders `<leader>` stands for.
#[derive(Clone, Debug, Default)]
pub(crate) struct Mappings {
    /// By mode, [`MapMode`]'s order.
    modes: [Vec<Mapping>; 6],
    /// `mapleader` (`\` when unset).
    pub leader: Option<Vec<Key>>,
    /// `maplocalleader` (`\` when unset).
    pub local_leader: Option<Vec<Key>>,
}

/// Vim's `maxmapdepth`: mappings applied with no typed key between them.
const MAX_DEPTH: usize = 1000;

/// A key waiting in a view's typeahead.
#[derive(Clone, Debug)]
pub(crate) struct Typed {
    pub item: MapItem,
    /// Mappings may apply to it (it is not a `noremap`'s right side).
    pub remap: bool,
    /// It came from a mapping's right side, not from the keyboard.
    pub mapped: bool,
}

impl Typed {
    fn key(&self) -> Option<Key> {
        match self.item {
            MapItem::Key(k) => Some(k),
            MapItem::Action(_) => None,
        }
    }
}

/// A char key's shift is in its case: the app may send it either way.
fn norm(k: Key) -> Key {
    match k.code {
        KeyCode::Char(_) => Key { shift: false, ..k },
        _ => k,
    }
}

/// How a key is shown in a mapping's listing: Vim's notation, with
/// `<Space>` for a space.
fn shown(k: &Key) -> String {
    if *k == Key::char(' ') {
        "<Space>".into()
    } else {
        k.to_string()
    }
}

fn shown_keys(keys: &[Key]) -> String {
    keys.iter().map(shown).collect()
}

fn shown_rhs(rhs: &[MapItem]) -> String {
    if rhs.is_empty() {
        return "<Nop>".into();
    }
    rhs.iter()
        .map(|i| match i {
            MapItem::Key(k) => shown(k),
            MapItem::Action(id) => format!("<Action>({id})"),
        })
        .collect()
}

/// A mapping as an app lists it (WEEP's Keymap tab): the same left and
/// right side in several modes is one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MappingInfo {
    /// The modes it is for, in Vim's order: `"normal"`, `"visual"`,
    /// `"select"`, `"operator"`, `"insert"`, `"command"`.
    pub modes: Vec<&'static str>,
    /// The left side as typed (the leader already put in).
    pub lhs: Vec<Key>,
    /// The left side in Vim's notation (`\ff`, `<C-h>`, `<Space>w`).
    pub lhs_text: String,
    /// The right side in Vim's notation (`<Action>(goto/file)`, `gj`,
    /// `<Nop>`).
    pub rhs_text: String,
    /// The action ids its right side runs (`<Action>(id)`), in order.
    pub actions: Vec<String>,
    pub noremap: bool,
}

impl MapMode {
    const ALL: [MapMode; 6] = [
        MapMode::Normal,
        MapMode::Visual,
        MapMode::Select,
        MapMode::OpPending,
        MapMode::Insert,
        MapMode::CmdLine,
    ];

    fn name(self) -> &'static str {
        match self {
            MapMode::Normal => "normal",
            MapMode::Visual => "visual",
            MapMode::Select => "select",
            MapMode::OpPending => "operator",
            MapMode::Insert => "insert",
            MapMode::CmdLine => "command",
        }
    }
}

impl Mappings {
    /// Every mapping, a left and right side defined in several modes once,
    /// in the order first met (by mode, then as defined).
    pub fn list(&self) -> Vec<MappingInfo> {
        let mut out: Vec<(MappingInfo, Vec<MapItem>)> = Vec::new();
        for mode in MapMode::ALL {
            for m in self.of(mode) {
                if let Some((info, _)) = out
                    .iter_mut()
                    .find(|(i, rhs)| i.lhs == m.lhs && *rhs == m.rhs && i.noremap == m.noremap)
                {
                    info.modes.push(mode.name());
                    continue;
                }
                let actions = m
                    .rhs
                    .iter()
                    .filter_map(|i| match i {
                        MapItem::Action(id) => Some(id.clone()),
                        MapItem::Key(_) => None,
                    })
                    .collect();
                out.push((
                    MappingInfo {
                        modes: vec![mode.name()],
                        lhs: m.lhs.clone(),
                        lhs_text: shown_keys(&m.lhs),
                        rhs_text: shown_rhs(&m.rhs),
                        actions,
                        noremap: m.noremap,
                    },
                    m.rhs.clone(),
                ));
            }
        }
        out.into_iter().map(|(i, _)| i).collect()
    }

    fn of(&self, mode: MapMode) -> &[Mapping] {
        &self.modes[mode as usize]
    }

    fn leader_keys(&self, local: bool) -> Vec<Key> {
        let l = if local {
            &self.local_leader
        } else {
            &self.leader
        };
        l.clone().unwrap_or_else(|| vec![Key::char('\\')])
    }

    pub fn clear(&mut self) {
        for m in &mut self.modes {
            m.clear();
        }
    }

    /// The Ctrl chords (lower-case letters and `[`) some left side starts
    /// with.
    pub fn ctrl_chords(&self) -> Vec<char> {
        let mut out: Vec<char> = self
            .modes
            .iter()
            .flatten()
            .filter_map(|m| m.lhs.first())
            .filter(|k| k.ctrl)
            .filter_map(|k| match k.code {
                KeyCode::Char(c) if c.is_ascii_alphabetic() || c == '[' => {
                    Some(c.to_ascii_lowercase())
                }
                _ => None,
            })
            .collect();
        out.sort_unstable();
        out.dedup();
        out
    }

    /// A side of a mapping in Vim's notation: `<leader>` and
    /// `<localleader>` as the leaders are now, `<Action>(id)`, the rest
    /// through [`parse_keys`].
    fn parse_side(&self, text: &str) -> Vec<MapItem> {
        let mut out = Vec::new();
        let mut plain = String::new();
        let mut rest = text;
        let flush = |plain: &mut String, out: &mut Vec<MapItem>| {
            out.extend(parse_keys(plain).into_iter().map(|k| MapItem::Key(norm(k))));
            plain.clear();
        };
        while let Some(c) = rest.chars().next() {
            if c == '<' {
                let lower = rest.to_ascii_lowercase();
                if lower.starts_with("<leader>") || lower.starts_with("<localleader>") {
                    flush(&mut plain, &mut out);
                    let local = lower.starts_with("<localleader>");
                    out.extend(self.leader_keys(local).into_iter().map(MapItem::Key));
                    rest = &rest[if local { 13 } else { 8 }..];
                    continue;
                }
                if lower.starts_with("<action>(") {
                    if let Some(end) = rest.find(')') {
                        flush(&mut plain, &mut out);
                        out.push(MapItem::Action(rest[9..end].trim().to_string()));
                        rest = &rest[end + 1..];
                        continue;
                    }
                }
            }
            plain.push(c);
            rest = &rest[c.len_utf8()..];
        }
        flush(&mut plain, &mut out);
        out
    }

    /// The listing of `modes`' mappings whose left side starts with
    /// `prefix`, as Vim prints it: the modes, the left side, `*` for a
    /// `noremap`, the right side.
    fn listing(&self, modes: &[MapMode], prefix: &[Key]) -> String {
        // The same mapping in several modes is one row.
        let mut rows: Vec<(String, String, bool, Vec<MapMode>)> = Vec::new();
        for &mode in modes {
            for m in self.of(mode) {
                if !m.lhs.starts_with(prefix) {
                    continue;
                }
                let lhs = shown_keys(&m.lhs);
                let rhs = shown_rhs(&m.rhs);
                match rows
                    .iter_mut()
                    .find(|r| r.0 == lhs && r.1 == rhs && r.2 == m.noremap)
                {
                    Some(r) => r.3.push(mode),
                    None => rows.push((lhs, rhs, m.noremap, vec![mode])),
                }
            }
        }
        if rows.is_empty() {
            return "No mapping found".into();
        }
        rows.sort_by(|a, b| a.0.cmp(&b.0));
        rows.iter()
            .map(|(lhs, rhs, noremap, modes)| {
                let mut lhs = lhs.clone();
                lhs.push(' ');
                format!(
                    "{:<3}{lhs:<12}{}{rhs}",
                    mode_label(modes),
                    if *noremap { "* " } else { "  " }
                )
            })
            .collect::<Vec<_>>()
            .join("\n")
    }
}

/// Vim's letters for a mapping's modes: blank for normal, visual, select
/// and operator pending together, `v` for visual and select, `!` for
/// insert and command line.
fn mode_label(modes: &[MapMode]) -> String {
    let has = |m: MapMode| modes.contains(&m);
    use MapMode::*;
    if has(Normal) && has(Visual) && has(Select) && has(OpPending) {
        return String::new();
    }
    let mut s = String::new();
    if has(Normal) {
        s.push('n');
    }
    match (has(Visual), has(Select)) {
        (true, true) => s.push('v'),
        (true, false) => s.push('x'),
        (false, true) => s.push('s'),
        _ => {}
    }
    if has(OpPending) {
        s.push('o');
    }
    match (has(Insert), has(CmdLine)) {
        (true, true) => s.push('!'),
        (true, false) => s.push('i'),
        (false, true) => s.push('c'),
        _ => {}
    }
    s
}

#[derive(Clone, Copy)]
enum MapCmd {
    Map { noremap: bool },
    Unmap,
    Clear,
}

/// The map commands: name, shortest abbreviation, what it does, its modes
/// (with `!`: insert and command line, for the ones of every mode).
const COMMANDS: &[(&str, usize, MapCmd, &str)] = &[
    ("map", 3, MapCmd::Map { noremap: false }, "nxso"),
    ("noremap", 2, MapCmd::Map { noremap: true }, "nxso"),
    ("unmap", 3, MapCmd::Unmap, "nxso"),
    ("mapclear", 4, MapCmd::Clear, "nxso"),
    ("nmap", 2, MapCmd::Map { noremap: false }, "n"),
    ("nnoremap", 2, MapCmd::Map { noremap: true }, "n"),
    ("nunmap", 3, MapCmd::Unmap, "n"),
    ("nmapclear", 5, MapCmd::Clear, "n"),
    ("vmap", 2, MapCmd::Map { noremap: false }, "xs"),
    ("vnoremap", 2, MapCmd::Map { noremap: true }, "xs"),
    ("vunmap", 2, MapCmd::Unmap, "xs"),
    ("vmapclear", 5, MapCmd::Clear, "xs"),
    ("xmap", 2, MapCmd::Map { noremap: false }, "x"),
    ("xnoremap", 2, MapCmd::Map { noremap: true }, "x"),
    ("xunmap", 2, MapCmd::Unmap, "x"),
    ("xmapclear", 5, MapCmd::Clear, "x"),
    ("smap", 4, MapCmd::Map { noremap: false }, "s"),
    ("snoremap", 4, MapCmd::Map { noremap: true }, "s"),
    ("sunmap", 4, MapCmd::Unmap, "s"),
    ("smapclear", 5, MapCmd::Clear, "s"),
    ("omap", 2, MapCmd::Map { noremap: false }, "o"),
    ("onoremap", 3, MapCmd::Map { noremap: true }, "o"),
    ("ounmap", 2, MapCmd::Unmap, "o"),
    ("omapclear", 5, MapCmd::Clear, "o"),
    ("imap", 2, MapCmd::Map { noremap: false }, "i"),
    ("inoremap", 3, MapCmd::Map { noremap: true }, "i"),
    ("iunmap", 2, MapCmd::Unmap, "i"),
    ("imapclear", 5, MapCmd::Clear, "i"),
    ("cmap", 2, MapCmd::Map { noremap: false }, "c"),
    ("cnoremap", 3, MapCmd::Map { noremap: true }, "c"),
    ("cunmap", 2, MapCmd::Unmap, "c"),
    ("cmapclear", 5, MapCmd::Clear, "c"),
];

/// Whether `name` is a map command (`:nnoremap`, `:vu`, `:mapclear!`),
/// whose argument ends at a `|`.
pub(crate) fn is_map_command(name: &str) -> bool {
    find_command(name).is_some()
}

/// A map command's kind, its modes, and whether it takes `!` (the ones of
/// every mode do: `:map!` is insert and command line).
fn find_command(name: &str) -> Option<(MapCmd, &'static str, bool)> {
    COMMANDS
        .iter()
        .find(|(full, min, _, _)| name.len() >= *min && full.starts_with(name))
        .map(|(_, _, cmd, modes)| (*cmd, *modes, *modes == "nxso"))
}

impl Vim {
    /// A map command, if `name` is one: `:map`, `:nnoremap`, `:iunmap`,
    /// `:mapclear!` and their kin.
    pub(crate) fn map_command(
        &mut self,
        name: &str,
        bang: bool,
        arg: &str,
        out: &mut Vec<Effect>,
    ) -> Option<Result<(), String>> {
        let (cmd, modes, takes_bang) = find_command(name)?;
        if bang && !takes_bang {
            return Some(Err("E477: No ! allowed".into()));
        }
        let modes: Vec<MapMode> = if bang { "ic" } else { modes }
            .chars()
            .filter_map(MapMode::of)
            .collect();
        Some(match cmd {
            MapCmd::Map { noremap } => self.map(&modes, noremap, arg, out),
            MapCmd::Unmap => self.unmap(&modes, arg),
            MapCmd::Clear => {
                for m in &modes {
                    self.mappings.modes[*m as usize].clear();
                }
                Ok(())
            }
        })
    }

    /// `:map {lhs} {rhs}`, `:map {lhs}` (the mappings starting with it),
    /// `:map` (every one).
    fn map(
        &mut self,
        modes: &[MapMode],
        noremap: bool,
        arg: &str,
        out: &mut Vec<Effect>,
    ) -> Result<(), String> {
        let mut s = arg.trim_start();
        let (mut nowait, mut unique) = (false, false);
        loop {
            let lower = s.to_ascii_lowercase();
            let Some(flag) = [
                "<buffer>",
                "<nowait>",
                "<silent>",
                "<special>",
                "<script>",
                "<unique>",
                "<expr>",
            ]
            .into_iter()
            .find(|f| lower.starts_with(f)) else {
                break;
            };
            match flag {
                "<expr>" => return Err("<expr> mappings are not supported".into()),
                "<nowait>" => nowait = true,
                "<unique>" => unique = true,
                _ => {}
            }
            s = s[flag.len()..].trim_start();
        }
        let (lhs_text, rhs_text) = match s.find([' ', '\t']) {
            Some(at) => (&s[..at], s[at..].trim_start_matches([' ', '\t'])),
            None => (s, ""),
        };
        let lhs: Vec<Key> = self
            .mappings
            .parse_side(lhs_text)
            .into_iter()
            .map(|i| match i {
                MapItem::Key(k) => Ok(k),
                MapItem::Action(_) => Err(format!("E474: Invalid argument: {lhs_text}")),
            })
            .collect::<Result<_, _>>()?;
        if rhs_text.is_empty() {
            out.push(Effect::Message(self.mappings.listing(modes, &lhs)));
            return Ok(());
        }
        let rhs_text = rhs_text.replace("\\|", "|").replace('\u{16}', "");
        let rhs = if rhs_text.eq_ignore_ascii_case("<nop>") {
            Vec::new()
        } else {
            self.mappings.parse_side(&rhs_text)
        };
        for &mode in modes {
            let list = &mut self.mappings.modes[mode as usize];
            if let Some(at) = list.iter().position(|m| m.lhs == lhs) {
                if unique {
                    return Err(format!(
                        "E227: Mapping already exists for {}",
                        shown_keys(&lhs)
                    ));
                }
                list.remove(at);
            }
            list.push(Mapping {
                lhs: lhs.clone(),
                rhs: rhs.clone(),
                noremap,
                nowait,
            });
        }
        Ok(())
    }

    /// `:unmap {lhs}`.
    fn unmap(&mut self, modes: &[MapMode], arg: &str) -> Result<(), String> {
        let mut s = arg.trim();
        while s.to_ascii_lowercase().starts_with("<buffer>") {
            s = s[8..].trim_start();
        }
        if s.is_empty() {
            return Err("E474: Invalid argument".into());
        }
        let lhs: Vec<Key> = self
            .mappings
            .parse_side(s)
            .into_iter()
            .filter_map(|i| match i {
                MapItem::Key(k) => Some(k),
                MapItem::Action(_) => None,
            })
            .collect();
        let mut found = false;
        for &mode in modes {
            let list = &mut self.mappings.modes[mode as usize];
            let before = list.len();
            list.retain(|m| m.lhs != lhs);
            found |= list.len() != before;
        }
        if found {
            Ok(())
        } else {
            Err("E31: No such mapping".into())
        }
    }
}

/// What the typeahead's first keys do now.
enum Match {
    /// They are the start of a longer mapping: wait for more.
    Wait,
    Apply(Mapping),
    /// The first key goes on unmapped.
    Pass,
}

impl Exec<'_> {
    /// A key from the keyboard, through the mappings; whether the engine
    /// took it.
    pub fn feed_key(&mut self, key: Key) -> bool {
        self.view.typeahead.push(Typed {
            item: MapItem::Key(key),
            remap: true,
            mapped: false,
        });
        self.drain(false, false)
    }

    /// Runs the typeahead until it is empty or waits for a longer
    /// mapping. `flush`: the wait ran out, so the keys waiting are taken
    /// as they are. `script`: `:normal`'s keys, which a failure ends.
    pub fn drain(&mut self, mut flush: bool, script: bool) -> bool {
        let mut consumed = true;
        while !self.view.typeahead.is_empty() {
            let decision = self.match_typeahead(flush);
            flush = false;
            match decision {
                Match::Wait => {
                    // A script's keys wait for nothing: the caller flushes.
                    if self.vim.options.timeout && !script {
                        self.out.push(Effect::Timeout(self.vim.options.timeoutlen));
                    }
                    return consumed;
                }
                Match::Apply(m) => {
                    self.view.map_depth += 1;
                    if self.view.map_depth > MAX_DEPTH {
                        self.view.typeahead.clear();
                        self.view.map_depth = 0;
                        self.error("E223: recursive mapping");
                        return true;
                    }
                    self.view.typeahead.drain(..m.lhs.len());
                    // A right side starting with its left side: that first
                    // key is not mapped again (Vi's rule).
                    let again = m.rhs.len() >= m.lhs.len()
                        && m.rhs
                            .iter()
                            .zip(&m.lhs)
                            .all(|(r, l)| *r == MapItem::Key(*l));
                    let items: Vec<Typed> = m
                        .rhs
                        .iter()
                        .enumerate()
                        .map(|(i, item)| Typed {
                            item: item.clone(),
                            remap: !m.noremap && !(again && i == 0),
                            mapped: true,
                        })
                        .collect();
                    self.view.typeahead.splice(0..0, items);
                }
                Match::Pass => {
                    let t = self.view.typeahead.remove(0);
                    if !t.mapped {
                        self.view.map_depth = 0;
                    }
                    let last = !t.mapped && self.view.typeahead.is_empty();
                    self.failed = false;
                    let took = match t.item {
                        MapItem::Key(k) => {
                            if !script {
                                if let Some((_, keys)) = &mut self.vim.recording {
                                    keys.push(k);
                                }
                            }
                            self.key(k)
                        }
                        MapItem::Action(id) => {
                            self.action(id);
                            true
                        }
                    };
                    if last {
                        consumed = took;
                    }
                    if self.failed {
                        // A failure ends the mapping's keys, as Vim
                        // flushes its typeahead.
                        if script {
                            self.view.typeahead.clear();
                        } else {
                            self.view.typeahead.retain(|t| !t.mapped);
                        }
                    }
                }
            }
        }
        consumed
    }

    fn match_typeahead(&self, flush: bool) -> Match {
        let Some((mode, counted)) = self.map_mode() else {
            return Match::Pass;
        };
        let ta = &self.view.typeahead;
        let keys: Vec<Key> = ta
            .iter()
            .take_while(|t| t.remap)
            .map_while(Typed::key)
            .map(norm)
            .collect();
        let run = keys.len();
        // A count's `0` is not mapped.
        if run == 0 || (counted && keys[0] == Key::char('0')) {
            return Match::Pass;
        }
        let maps = self.vim.mappings.of(mode);
        let full = maps
            .iter()
            .filter(|m| !m.lhs.is_empty() && keys.starts_with(&m.lhs))
            .max_by_key(|m| m.lhs.len());
        let longer = run == ta.len()
            && maps
                .iter()
                .any(|m| m.lhs.len() > run && m.lhs.starts_with(&keys));
        if longer && !flush && !full.is_some_and(|m| m.nowait) {
            return Match::Wait;
        }
        match full {
            Some(m) => Match::Apply(m.clone()),
            None => Match::Pass,
        }
    }

    /// The mode whose mappings apply to the next key, and whether a count
    /// was typed; none where Vim maps nothing: a command's char argument
    /// (`f`, `r`, `m`, a register's name), insert's and the command line's
    /// Ctrl+R, `:s///c`'s question.
    fn map_mode(&self) -> Option<(MapMode, bool)> {
        if self.view.confirm.is_some() {
            return None;
        }
        let mode = match self.view.mode {
            Mode::Insert | Mode::Replace => {
                let pending = self
                    .view
                    .insert
                    .as_ref()
                    .is_some_and(|i| i.register_pending);
                return (!pending).then_some((MapMode::Insert, false));
            }
            Mode::CommandLine => {
                let pending = self.view.cmd.as_ref().is_some_and(|c| c.register_pending);
                return (!pending).then_some((MapMode::CmdLine, false));
            }
            Mode::Normal => MapMode::Normal,
            Mode::Visual(_) => MapMode::Visual,
            Mode::Select(_) => MapMode::Select,
        };
        let p = &self.view.pending;
        let (mut i, mut counted) = (0, false);
        loop {
            match p.get(i).and_then(Key::plain) {
                Some(d) if d.is_ascii_digit() && (d != '0' || counted) => {
                    counted = true;
                    i += 1;
                }
                Some('"') if i + 1 < p.len() => i += 2,
                _ => break,
            }
        }
        if i == p.len() {
            return Some((mode, counted));
        }
        // An operator waiting for its motion: operator pending mode.
        if mode == MapMode::Normal {
            let flags = self.flags();
            let mut probe = p.clone();
            probe.push(Key::char('l'));
            let op = matches!(parse(p, false, &flags), Parse::More)
                && matches!(
                    parse(&probe, false, &flags),
                    Parse::Done(c) if matches!(c.what, What::Op(_, Target::Motion(Motion::Right)))
                );
            if op {
                return Some((MapMode::OpPending, false));
            }
        }
        None
    }

    /// `<Action>(id)` or `:action {id}`: a count typed before it runs it
    /// that many times.
    pub fn action(&mut self, id: String) {
        let p = &self.view.pending;
        let mut n = 1;
        if self.view.mode != Mode::CommandLine
            && !p.is_empty()
            && p.iter()
                .all(|k| k.plain().is_some_and(|c| c.is_ascii_digit()))
        {
            let digits: String = p.iter().filter_map(Key::plain).collect();
            n = digits.parse::<usize>().unwrap_or(1).clamp(1, 999);
            self.view.pending.clear();
        }
        for _ in 0..n {
            self.out.push(Effect::Action(id.clone()));
        }
    }

    /// `:normal`'s keys through the mappings, the last ones taken as they
    /// are when they would wait.
    pub fn play_mapped(&mut self, keys: &[Key]) {
        let saved = std::mem::take(&mut self.view.typeahead);
        let depth = self.view.map_depth;
        self.view.typeahead = keys
            .iter()
            .map(|&k| Typed {
                item: MapItem::Key(k),
                remap: true,
                mapped: false,
            })
            .collect();
        let mut flush = false;
        while !self.view.typeahead.is_empty() {
            self.drain(flush, true);
            flush = true;
        }
        self.view.typeahead = saved;
        self.view.map_depth = depth;
    }
}
