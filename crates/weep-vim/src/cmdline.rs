//! The command line (`:`, `/`, `?`) with its own line editing and
//! history, searches, and the ex commands.

use crate::engine::*;
use crate::key::{Key, KeyCode};
use crate::motion::*;
use crate::normal::{shift_row, Motion, Target};
use crate::register::{Register, Registers, Write};
use crate::search::{compile, find};
use std::ops::Range;
use weep_text::Indent;

impl Exec<'_> {
    pub fn open_command_line(
        &mut self,
        prefix: char,
        op: Option<crate::normal::PendingOp>,
        count: Option<usize>,
    ) {
        let visual = self.visual_kind();
        self.view.cmd = Some(CmdLine {
            prefix,
            text: Vec::new(),
            caret: 0,
            history: None,
            typed: String::new(),
            register_pending: false,
            origin: self.heads(),
            op,
            visual,
        });
        self.view.cmd_count = count;
        self.view.mode = Mode::CommandLine;
    }

    fn close_command_line(&mut self) -> Option<CmdLine> {
        let c = self.view.cmd.take()?;
        self.view.preview = None;
        self.view.mode = match c.visual {
            Some(kind) => Mode::Visual(kind),
            None => Mode::Normal,
        };
        if c.visual.is_some() {
            self.render_visual();
        }
        Some(c)
    }

    pub fn cmdline_key(&mut self, key: Key) -> bool {
        let Some(mut c) = self.view.cmd.take() else {
            self.view.mode = Mode::Normal;
            return false;
        };
        if c.register_pending {
            c.register_pending = false;
            let text = if key.is_ctrl('w') {
                self.word_under(self.head()).map(|(r, _)| self.buf.slice(r))
            } else {
                key.plain()
                    .and_then(|r| self.read_register(Some(r)))
                    .map(|r| r.text)
            };
            if let Some(t) = text {
                let t: Vec<char> = t
                    .trim_end_matches('\n')
                    .chars()
                    .map(|c| if c == '\n' { '\r' } else { c })
                    .collect();
                let n = t.len();
                c.text.splice(c.caret..c.caret, t);
                c.caret += n;
            }
            self.view.cmd = Some(c);
            self.update_preview();
            return true;
        }
        if key.is_escape() {
            self.view.cmd = Some(c);
            self.close_command_line();
            self.after_command();
            return true;
        }
        if key.is_enter() {
            self.view.cmd = Some(c);
            self.run_command_line();
            return true;
        }
        let history_len = if c.prefix == ':' {
            self.vim.command_history.len()
        } else {
            self.vim.search_history.len()
        };
        match key.code {
            _ if key.is_backspace() => {
                if c.text.is_empty() {
                    self.view.cmd = Some(c);
                    self.close_command_line();
                    self.after_command();
                    return true;
                }
                if c.caret > 0 {
                    c.caret -= 1;
                    c.text.remove(c.caret);
                }
            }
            KeyCode::Delete if !key.ctrl && c.caret < c.text.len() => {
                c.text.remove(c.caret);
            }
            KeyCode::Left if !key.ctrl => c.caret = c.caret.saturating_sub(1),
            KeyCode::Right if !key.ctrl => c.caret = (c.caret + 1).min(c.text.len()),
            KeyCode::Home => c.caret = 0,
            KeyCode::End => c.caret = c.text.len(),
            KeyCode::Up | KeyCode::Down => {
                self.view.cmd = Some(c);
                self.history_step(key.code == KeyCode::Up, history_len);
                return true;
            }
            KeyCode::Char('b') if key.ctrl => c.caret = 0,
            KeyCode::Char('e') if key.ctrl => c.caret = c.text.len(),
            KeyCode::Char('p') | KeyCode::Char('n') if key.ctrl => {
                let up = key.is_ctrl('p');
                self.view.cmd = Some(c);
                self.history_step(up, history_len);
                return true;
            }
            KeyCode::Char('r') if key.ctrl => c.register_pending = true,
            KeyCode::Char('w') if key.ctrl => {
                let mut p = c.caret;
                while p > 0 && c.text[p - 1] == ' ' {
                    p -= 1;
                }
                if p > 0 {
                    let cls = class(c.text[p - 1], false);
                    while p > 0 && c.text[p - 1] != ' ' && class(c.text[p - 1], false) == cls {
                        p -= 1;
                    }
                }
                c.text.drain(p..c.caret);
                c.caret = p;
            }
            KeyCode::Char('u') if key.ctrl => {
                c.text.drain(..c.caret);
                c.caret = 0;
            }
            KeyCode::Char(ch) if !key.ctrl && !key.alt => {
                c.text.insert(c.caret, ch);
                c.caret += 1;
            }
            KeyCode::Tab => {}
            _ => {}
        }
        self.view.cmd = Some(c);
        self.update_preview();
        true
    }

    fn history_step(&mut self, up: bool, len: usize) {
        let Some(c) = &mut self.view.cmd else {
            return;
        };
        let history = if c.prefix == ':' {
            &self.vim.command_history
        } else {
            &self.vim.search_history
        };
        if c.history.is_none() {
            c.typed = c.text.iter().collect();
        }
        let mut at = c.history.unwrap_or(len);
        loop {
            if up {
                if at == 0 {
                    return;
                }
                at -= 1;
            } else {
                at += 1;
                if at >= len {
                    c.history = None;
                    c.text = c.typed.chars().collect();
                    c.caret = c.text.len();
                    return;
                }
            }
            if history[at].starts_with(&c.typed) {
                break;
            }
        }
        c.history = Some(at);
        c.text = history[at].chars().collect();
        c.caret = c.text.len();
    }

    /// incsearch: the match the search typed so far would go to.
    fn update_preview(&mut self) {
        self.view.preview = None;
        let Some(c) = &self.view.cmd else {
            return;
        };
        if c.prefix == ':' || !self.vim.options.incsearch {
            return;
        }
        let text: String = c.text.iter().collect();
        let (pattern, _) = split_search(&text, c.prefix);
        if pattern.is_empty() {
            return;
        }
        let from = c.origin.get(self.primary()).copied().unwrap_or(0);
        let forward = c.prefix == '/';
        if let Ok(re) = compile(&self.vim.options, &pattern, false) {
            if let Some((range, _)) = find(self.buf, &re, from, forward, self.vim.options.wrapscan)
            {
                self.view.preview = Some(range);
            }
        }
    }

    fn run_command_line(&mut self) {
        let count = self.view.cmd_count.take();
        let Some(c) = self.close_command_line() else {
            return;
        };
        let text: String = c.text.iter().collect();
        if c.prefix == ':' {
            if text.trim().is_empty() {
                self.after_command();
                return;
            }
            push_history(&mut self.vim.command_history, &text);
            self.vim.registers.command = text.clone();
            // `:'<,'>` from visual mode leaves it.
            if c.visual.is_some() {
                self.leave_visual(None);
            }
            self.ex(&text);
            self.after_command();
            return;
        }
        let forward = c.prefix == '/';
        let (pattern, offset) = split_search(&text, c.prefix);
        let offset = parse_offset(&offset);
        let pattern = if pattern.is_empty() {
            match &self.vim.last_search {
                Some(s) => s.pattern.clone(),
                None => {
                    self.error("E35: No previous regular expression");
                    self.after_command();
                    return;
                }
            }
        } else {
            pattern
        };
        if !text.is_empty() {
            push_history(&mut self.vim.search_history, &text);
        }
        self.set_search(&pattern, forward, offset.clone());
        let motion = Motion::Search {
            pattern,
            forward,
            offset,
        };
        if let Some(op) = c.op {
            let mut keys = op.keys.clone();
            keys.push(Key::char(c.prefix));
            keys.extend(text.chars().map(Key::char));
            keys.push(Key::named(KeyCode::Enter));
            let dot = (op.op != crate::normal::Op::Yank).then_some((keys, op.count, None));
            self.operator(op.op, op.reg, op.count, &Target::Motion(motion), dot);
        } else if c.visual.is_some() {
            self.visual_search(&motion, count);
        } else {
            self.normal_motion(&motion, count);
        }
        self.after_command();
    }

    fn visual_search(&mut self, m: &Motion, count: Option<usize>) {
        let head = self.view.visual.first().map(|v| v.head).unwrap_or(0);
        if let Some((to, _, _)) = self.target(m, head, count, false, None) {
            if let Some(v) = self.view.visual.first_mut() {
                v.head = to;
            }
            self.render_visual();
        }
    }

    /// The last search becomes `pattern`, its highlight on.
    pub fn set_search(&mut self, pattern: &str, forward: bool, offset: SearchOffset) {
        self.vim.last_search = Some(LastSearch {
            pattern: pattern.to_string(),
            forward,
            offset,
        });
        self.vim.registers.search = pattern.to_string();
        self.vim.highlight = true;
        self.highlight_effect();
    }

    pub fn highlight_effect(&mut self) {
        self.vim.highlight_effect(&mut self.out);
    }

    /// The search motion: `n` matches of `pattern` from `from`, with the
    /// offset applied.
    pub fn search_motion(
        &mut self,
        pattern: &str,
        forward: bool,
        offset: &SearchOffset,
        from: usize,
        n: usize,
        star: bool,
    ) -> Option<(usize, crate::normal::Kind, Option<usize>)> {
        use crate::normal::Kind;
        let re = match compile(&self.vim.options, pattern, star) {
            Ok(re) => re,
            Err(e) => {
                self.error(e);
                return None;
            }
        };
        let wrap = self.vim.options.wrapscan;
        let mut p = from;
        // A search to a match's end starts past the one the caret ends.
        if offset.end && forward {
            p = from;
        }
        let mut found = None;
        for _ in 0..n {
            match find(self.buf, &re, p, forward, wrap) {
                Some((range, wrapped)) => {
                    if wrapped {
                        self.out.push(Effect::Message(
                            if forward {
                                "search hit BOTTOM, continuing at TOP"
                            } else {
                                "search hit TOP, continuing at BOTTOM"
                            }
                            .into(),
                        ));
                    }
                    p = range.start;
                    found = Some(range);
                }
                None => {
                    self.error(if wrap {
                        format!("E486: Pattern not found: {pattern}")
                    } else if forward {
                        format!("E385: Search hit BOTTOM without match for: {pattern}")
                    } else {
                        format!("E384: Search hit TOP without match for: {pattern}")
                    });
                    return None;
                }
            }
        }
        let range = found?;
        let b = &*self.buf;
        if let Some(lines) = offset.lines {
            let row =
                (row_of(b, range.start) as isize + lines).clamp(0, last_row(b) as isize) as usize;
            return Some((first_non_blank(b, row), Kind::Linewise, None));
        }
        let len = b.len_chars() as isize;
        if offset.end {
            let at = (range.end as isize - 1 + offset.chars).clamp(0, (len - 1).max(0)) as usize;
            Some((at, Kind::Inclusive, None))
        } else {
            let at = (range.start as isize + offset.chars).clamp(0, len.max(0)) as usize;
            Some((at, Kind::Exclusive, None))
        }
    }

    // ---- ex ------------------------------------------------------------------

    /// Runs an ex command line, as one undo step.
    pub fn ex(&mut self, line: &str) {
        let depth = self.buf.undo_depth();
        if let Err(e) = self.ex_line(line) {
            self.error(e);
        }
        if self.view.confirm.is_none() {
            self.buf.merge_undo_steps(depth);
        }
        if self.view.mode == Mode::Normal && self.view.confirm.is_none() {
            self.clamp_carets();
        }
    }

    fn cur_line(&self) -> usize {
        row_of(self.buf, self.head()) + 1
    }

    fn last_line(&self) -> usize {
        last_row(self.buf) + 1
    }

    /// One address (a 1-based line; 0 above the first) at `s[*i..]`.
    fn address(&mut self, s: &[char], i: &mut usize) -> Result<Option<usize>, String> {
        let mut base: Option<isize> = None;
        match s.get(*i) {
            Some(c) if c.is_ascii_digit() => {
                let mut n = 0isize;
                while let Some(d) = s.get(*i).and_then(|c| c.to_digit(10)) {
                    n = n * 10 + d as isize;
                    *i += 1;
                }
                base = Some(n);
            }
            Some('.') => {
                *i += 1;
                base = Some(self.cur_line() as isize);
            }
            Some('$') => {
                *i += 1;
                base = Some(self.last_line() as isize);
            }
            Some('\'') => {
                let name = *s.get(*i + 1).ok_or("E20: Mark not set")?;
                *i += 2;
                let (file, at) = self.mark(name).ok_or("E20: Mark not set")?;
                if file.is_some() {
                    return Err("E20: Mark not set".into());
                }
                base = Some(row_of(self.buf, at) as isize + 1);
            }
            Some(&d @ ('/' | '?')) => {
                *i += 1;
                let mut pat = String::new();
                while let Some(&c) = s.get(*i) {
                    *i += 1;
                    if c == '\\' {
                        if let Some(&n) = s.get(*i) {
                            if n != d {
                                pat.push('\\');
                            }
                            pat.push(n);
                            *i += 1;
                        }
                        continue;
                    }
                    if c == d {
                        break;
                    }
                    pat.push(c);
                }
                let pat = if pat.is_empty() {
                    self.vim
                        .last_search
                        .as_ref()
                        .map(|s| s.pattern.clone())
                        .ok_or("E35: No previous regular expression")?
                } else {
                    pat
                };
                let re = compile(&self.vim.options, &pat, false)?;
                let b = &*self.buf;
                let row = self.cur_line() - 1;
                let from = if d == '/' {
                    line_end(b, row)
                } else {
                    line_start(b, row)
                };
                let (range, _) = find(b, &re, from, d == '/', self.vim.options.wrapscan)
                    .ok_or(format!("E486: Pattern not found: {pat}"))?;
                self.set_search(&pat, d == '/', SearchOffset::default());
                base = Some(row_of(self.buf, range.start) as isize + 1);
            }
            Some('+') | Some('-') => base = Some(self.cur_line() as isize),
            _ => {}
        }
        let Some(mut n) = base else {
            return Ok(None);
        };
        while let Some(&c @ ('+' | '-')) = s.get(*i) {
            *i += 1;
            let mut d = 0isize;
            let mut any = false;
            while let Some(x) = s.get(*i).and_then(|c| c.to_digit(10)) {
                d = d * 10 + x as isize;
                *i += 1;
                any = true;
            }
            let d = if any { d } else { 1 };
            n += if c == '+' { d } else { -d };
        }
        if n < 0 || n as usize > self.last_line() {
            return Err("E16: Invalid range".into());
        }
        Ok(Some(n as usize))
    }

    /// A range: `%`, one address, or two around `,` or `;`.
    fn range(&mut self, s: &[char], i: &mut usize) -> Result<Option<(usize, usize)>, String> {
        if s.get(*i) == Some(&'%') {
            *i += 1;
            return Ok(Some((1, self.last_line())));
        }
        let a = self.address(s, i)?;
        match s.get(*i) {
            Some(&sep @ (',' | ';')) => {
                *i += 1;
                let a = a.unwrap_or(self.cur_line());
                if sep == ';' {
                    let at = line_start(self.buf, a.saturating_sub(1));
                    self.set_carets(vec![at], 0);
                }
                let b = self.address(s, i)?.unwrap_or(self.cur_line());
                Ok(Some((a.min(b), a.max(b))))
            }
            _ => Ok(a.map(|a| (a, a))),
        }
    }

    pub fn ex_line(&mut self, line: &str) -> Result<(), String> {
        let s: Vec<char> = line.trim_start_matches([' ', ':', '\t']).chars().collect();
        let mut i = 0;
        let range = self.range(&s, &mut i)?;
        while s.get(i) == Some(&' ') {
            i += 1;
        }
        let start = i;
        while s.get(i).is_some_and(|c| c.is_ascii_alphabetic()) {
            i += 1;
        }
        if i == start && s.get(i).is_some_and(|c| "&<>!=~#".contains(*c)) {
            i += 1;
        }
        let name: String = s[start..i].iter().collect();
        let bang = s.get(i) == Some(&'!') && !name.is_empty() && name != "!";
        if bang {
            i += 1;
        }
        let rest: String = s[i..].iter().collect();
        // `:nmap a b | nmap c d`: a command after a `|`.
        let (rest, next) = if sees_bar(&name) {
            let (a, b) = split_bar(&rest);
            (a.to_string(), b.map(str::to_string))
        } else {
            (rest, None)
        };
        let arg = rest.trim().to_string();
        let path = (!arg.is_empty()).then(|| arg.clone());
        let is = |full: &str, min: usize| name.len() >= min && full.starts_with(name.as_str());
        let cur = self.cur_line();
        let (first, last) = range.unwrap_or((cur, cur));
        let rows = (first.max(1) - 1, last.max(1) - 1);
        if name.is_empty() {
            if let Some((_, l)) = range {
                self.push_jump();
                let row = l.max(1) - 1;
                let at = first_non_blank(self.buf, row);
                self.set_carets(vec![at], 0);
            }
            return Ok(());
        }
        let free = self.vim.free_command(
            &name,
            bang,
            &rest,
            Some(&mut self.buf.indent),
            &mut self.out,
        );
        if let Some(done) = free {
            done?;
            return match next {
                Some(next) => self.ex_line(&next),
                None => Ok(()),
            };
        }
        match () {
            _ if is("write", 1) => self.out.push(Effect::Write { path, force: bang }),
            _ if is("wq", 2) => self.out.push(Effect::WriteClose),
            _ if is("xit", 1) || is("exit", 3) => self.out.push(if self.buf.is_dirty() {
                Effect::WriteClose
            } else {
                Effect::Close { force: false }
            }),
            _ if is("quit", 1) => self.out.push(Effect::Close { force: bang }),
            _ if is("qall", 2) || is("quitall", 5) => self.out.push(Effect::QuitAll {
                force: bang,
                write: false,
            }),
            _ if is("wall", 2) => self.out.push(Effect::WriteAll),
            _ if is("wqall", 3) || is("xall", 2) => self.out.push(Effect::QuitAll {
                force: bang,
                write: true,
            }),
            _ if is("edit", 1) => self.out.push(Effect::Edit { path, force: bang }),
            _ if is("split", 2) || is("new", 3) => self.out.push(Effect::Split {
                vertical: false,
                path,
            }),
            _ if is("vsplit", 2) || is("vnew", 3) => self.out.push(Effect::Split {
                vertical: true,
                path,
            }),
            _ if is("close", 3) => self.out.push(Effect::Close { force: bang }),
            _ if is("only", 2) => self.out.push(Effect::CloseOthers),
            _ if is("tabnext", 4) => self.out.push(Effect::NextTab(1)),
            _ if is("tabnew", 6) || is("tabedit", 4) => self.out.push(Effect::NewTab(path)),
            _ if is("tabclose", 4) => self.out.push(Effect::Close { force: bang }),
            _ if is("bnext", 2) || is("bprevious", 2) || is("bNext", 2) => {
                let n = match arg.parse::<usize>() {
                    Ok(n) => n,
                    Err(_) if arg.is_empty() => range.map_or(1, |(_, l)| l.max(1)),
                    Err(_) => return Err(format!("E488: Trailing characters: {arg}")),
                };
                let n = n as isize;
                self.out
                    .push(Effect::NextTab(if name.starts_with("bn") { n } else { -n }));
            }
            _ if name == "ls" || name == "buffers" || name == "files" => {
                self.out.push(Effect::ListBuffers)
            }
            _ if is("buffer", 1) => {
                let which = match (arg.is_empty(), range) {
                    (false, _) => Some(arg.clone()),
                    (true, Some((_, l))) => Some(l.to_string()),
                    (true, None) => None,
                };
                if let Some(which) = which {
                    self.out.push(Effect::Buffer(which));
                }
            }
            _ if is("read", 1) => {
                let shell = bang || arg.starts_with('!');
                let what = arg.trim_start_matches('!').trim();
                self.read_below(last, what, shell)?;
            }
            _ if name == "!" => {
                let shell = self
                    .ctx
                    .shell
                    .ok_or("Shell commands are not available here")?;
                if arg.is_empty() {
                    return Err("E471: Argument required".into());
                }
                match range {
                    Some(_) => self.filter(rows, &arg)?,
                    None => {
                        let output = shell(&arg, "")?;
                        let output = output.trim_end_matches('\n');
                        if !output.is_empty() {
                            self.out.push(Effect::Message(output.to_string()));
                        }
                    }
                }
            }
            _ if is("action", 3) => {
                if arg.is_empty() {
                    return Err("E471: Argument required".into());
                }
                self.action(arg.clone());
            }
            _ if is("source", 2) => self.source_file(&arg)?,
            _ if is("tabprevious", 4) || is("tabNext", 4) => self.out.push(Effect::NextTab(-1)),
            _ if is("substitute", 1) || name == "&" || name == "~" => {
                return self.substitute(rows, &rest);
            }
            _ if is("global", 1) || is("vglobal", 1) => {
                let invert = bang || name.starts_with('v');
                let rows = range.map(|_| rows).unwrap_or((0, last_row(self.buf)));
                return self.global(rows, &rest, invert);
            }
            _ if is("delete", 1) => {
                let (reg, rows) = self.reg_and_count(&arg, rows)?;
                let text = self.rows_text(rows);
                self.write_register(reg, Register::lines(text), Write::Delete { big: true });
                let range = rows_range(self.buf, rows.0, rows.1);
                self.cur
                    .replace_ranges_in_place(self.buf, vec![(range, String::new())]);
                let row = rows.0.min(last_row(self.buf));
                let at = first_non_blank(self.buf, row);
                self.set_carets(vec![at], 0);
            }
            _ if is("yank", 1) => {
                let (reg, rows) = self.reg_and_count(&arg, rows)?;
                let text = self.rows_text(rows);
                self.write_register(reg, Register::lines(text), Write::Yank);
            }
            _ if is("move", 1) => {
                let mut j = 0;
                let to: Vec<char> = arg.chars().collect();
                let dest = self.address(&to, &mut j)?.ok_or("E14: Invalid address")?;
                if dest > rows.0 && dest <= rows.1 {
                    return Err("E134: Cannot move a range of lines into itself".into());
                }
                // One edit over the rows that change places, so what
                // follows them (`:g`'s rows) keeps its place.
                let b = &*self.buf;
                let moved: Vec<String> = (rows.0..=rows.1).map(|r| b.line(r)).collect();
                let count = moved.len();
                let (first, last, lines, caret_row) = if dest > rows.1 {
                    let mut lines: Vec<String> = (rows.1 + 1..dest).map(|r| b.line(r)).collect();
                    lines.extend(moved);
                    (rows.0, dest - 1, lines, dest - 1)
                } else {
                    let mut lines = moved;
                    lines.extend((dest..rows.0).map(|r| b.line(r)));
                    (dest, rows.1, lines, dest + count - 1)
                };
                if first < last || dest < rows.0 {
                    let range = line_start(b, first)..line_end(b, last);
                    self.cur
                        .replace_ranges_in_place(self.buf, vec![(range, lines.join("\n"))]);
                }
                let at = first_non_blank(self.buf, caret_row);
                self.set_carets(vec![at], 0);
            }
            _ if name == "t" || is("copy", 2) => {
                let mut j = 0;
                let to: Vec<char> = arg.chars().collect();
                let dest = self.address(&to, &mut j)?.ok_or("E14: Invalid address")?;
                let text = self.rows_text(rows);
                let count = rows.1 - rows.0 + 1;
                self.insert_rows_after(dest, &text);
                let at = first_non_blank(self.buf, dest + count - 1);
                self.set_carets(vec![at], 0);
            }
            _ if name == ">" || name == "<" => {
                let levels = 1 + arg.chars().take_while(|c| c.to_string() == name).count();
                let rest: String = arg.chars().skip_while(|c| c.to_string() == name).collect();
                let rows = match rest.trim().parse::<usize>() {
                    Ok(n) if n > 0 => (rows.1, (rows.1 + n - 1).min(last_row(self.buf))),
                    _ => rows,
                };
                let b = &*self.buf;
                let edits: Vec<(Range<usize>, String)> = (rows.0..=rows.1)
                    .filter_map(|row| shift_row(b, row, name == ">", levels))
                    .map(|(r, t, _)| (r, t))
                    .collect();
                self.cur.replace_ranges_in_place(self.buf, edits);
                let at = first_non_blank(self.buf, rows.1);
                self.set_carets(vec![at], 0);
            }
            _ if is("join", 1) => {
                let rows = match arg.parse::<usize>() {
                    Ok(n) if n > 0 => (rows.1, rows.1 + n - 1),
                    _ if range.is_some_and(|(a, b)| a != b) => rows,
                    _ => (rows.0, rows.0 + 1),
                };
                let at = line_start(self.buf, rows.0);
                self.set_carets(vec![at], 0);
                self.join(vec![(rows.0, (rows.1 - rows.0 + 1).max(2))], !bang);
            }
            _ if is("sort", 3) => {
                let rows = range.map(|_| rows).unwrap_or((0, last_row(self.buf)));
                self.sort(rows, bang, &arg)?;
            }
            _ if is("normal", 4) => {
                if arg.is_empty() && rest.is_empty() {
                    return Err("E471: Argument required".into());
                }
                let keys: Vec<Key> = rest.trim_start().chars().map(Key::char).collect();
                match range {
                    Some(_) => {
                        let starts: Vec<usize> =
                            (rows.0..=rows.1).map(|r| line_start(self.buf, r)).collect();
                        self.each_line(starts, |ex| ex.normal(&keys, !bang));
                    }
                    None => self.normal(&keys, !bang),
                }
            }
            _ if is("registers", 3) || is("display", 2) => {
                let mut lines = vec!["Type Name Content".to_string()];
                let wanted: Vec<char> = arg.chars().filter(|c| !c.is_whitespace()).collect();
                for (c, r) in self.vim.registers.list() {
                    if !wanted.is_empty() && !wanted.contains(&c) {
                        continue;
                    }
                    lines.push(format!(
                        "  {}  \"{c}   {}",
                        kind_letter(r.kind),
                        printable(&r.text)
                    ));
                }
                self.out.push(Effect::Message(lines.join("\n")));
            }
            _ if (name.len() == 2 && name.starts_with('k'))
                || (is("mark", 2) && name.len() <= 4) =>
            {
                let c = if name.starts_with('k') {
                    name.chars().nth(1).unwrap()
                } else {
                    arg.chars().next().ok_or("E471: Argument required")?
                };
                let at = line_start(self.buf, rows.1);
                self.set_mark(c, at);
            }
            _ if is("marks", 4) => {
                self.sync_marks();
                let key = self.file_key();
                let mut lines = vec!["mark line  col file/text".to_string()];
                let mut marks: Vec<(char, usize)> = self
                    .vim
                    .marks
                    .get(&key)
                    .map(|m| m.marks.iter().map(|(c, a)| (*c, *a)).collect())
                    .unwrap_or_default();
                marks.sort_by_key(|(c, _)| {
                    let order = "'abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ\"[]^.<>";
                    order.find(*c).unwrap_or(99)
                });
                let wanted: Vec<char> = arg.chars().filter(|c| !c.is_whitespace()).collect();
                for (c, at) in marks {
                    if !wanted.is_empty() && !wanted.contains(&c) {
                        continue;
                    }
                    let at = at.min(self.buf.len_chars());
                    let p = point(self.buf, at);
                    let text = self.buf.line(p.row);
                    lines.push(format!(
                        " {c} {:>6} {:>4} {}",
                        p.row + 1,
                        p.column,
                        text.trim()
                    ));
                }
                let mut others: Vec<(char, String)> = self
                    .vim
                    .global_marks
                    .iter()
                    .filter(|(_, f)| **f != key)
                    .map(|(c, f)| (*c, f.clone()))
                    .collect();
                others.sort();
                for (c, f) in others {
                    if wanted.is_empty() || wanted.contains(&c) {
                        lines.push(format!(" {c} {:>6} {:>4} {f}", "", ""));
                    }
                }
                self.out.push(Effect::Message(lines.join("\n")));
            }
            _ if is("delmarks", 4) => {
                self.sync_marks();
                let key = self.file_key();
                let names: Vec<char> = if bang {
                    ('a'..='z').collect()
                } else {
                    let a: Vec<char> = arg.chars().filter(|c| !c.is_whitespace()).collect();
                    let mut out = Vec::new();
                    let mut k = 0;
                    while k < a.len() {
                        if a.get(k + 1) == Some(&'-') && k + 2 < a.len() {
                            out.extend(a[k]..=a[k + 2]);
                            k += 3;
                        } else {
                            out.push(a[k]);
                            k += 1;
                        }
                    }
                    out
                };
                if names.is_empty() {
                    return Err("E471: Argument required".into());
                }
                for c in names {
                    if c.is_ascii_uppercase() {
                        if let Some(f) = self.vim.global_marks.remove(&c) {
                            if let Some(m) = self.vim.marks.get_mut(&f) {
                                m.marks.remove(&c);
                            }
                        }
                    } else if let Some(m) = self.vim.marks.get_mut(&key) {
                        m.marks.remove(&c);
                    }
                }
            }
            _ if is("nohlsearch", 3) => {
                self.vim.highlight = false;
                self.out.push(Effect::SearchHighlight(None));
            }
            _ if is("undo", 1) => {
                self.cur.undo(self.buf);
            }
            _ if is("redo", 3) => {
                self.cur.redo(self.buf);
            }
            _ if is("put", 2) => {
                let reg = arg.chars().next();
                let r = self.read_register(reg).ok_or("E353: Nothing in register")?;
                let mut text = r.text.clone();
                if !text.ends_with('\n') {
                    text.push('\n');
                }
                let after = if bang { rows.1 } else { rows.1 + 1 };
                let count = text.matches('\n').count();
                self.insert_rows_after(after, &text);
                let at = first_non_blank(self.buf, after + count - 1);
                self.set_carets(vec![at], 0);
            }
            _ if is("print", 1) || is("number", 2) || name == "#" => {
                let b = &*self.buf;
                let lines: Vec<String> = (rows.0..=rows.1)
                    .map(|r| {
                        if name == "p" || name.starts_with("pr") {
                            b.line(r)
                        } else {
                            format!("{:>3} {}", r + 1, b.line(r))
                        }
                    })
                    .collect();
                self.out.push(Effect::Message(lines.join("\n")));
                let at = first_non_blank(self.buf, rows.1);
                self.set_carets(vec![at], 0);
            }
            _ if name == "k" || is("mark", 2) => {
                let c = arg.chars().next().ok_or("E471: Argument required")?;
                let at = line_start(self.buf, rows.1);
                self.set_mark(c, at);
            }
            _ => return Err(format!("E492: Not an editor command: {}", line.trim())),
        }
        match next {
            Some(next) => self.ex_line(&next),
            None => Ok(()),
        }
    }

    /// `:r {file}` and `:r !{cmd}`: the file's lines, or the command's
    /// output, below line `line` (1-based; 0 above the first), the caret
    /// on the first of them.
    fn read_below(&mut self, line: usize, what: &str, shell: bool) -> Result<(), String> {
        let text = if shell {
            if what.is_empty() {
                return Err("E471: Argument required".into());
            }
            let run = self
                .ctx
                .shell
                .ok_or("Shell commands are not available here")?;
            run(what, "")?
        } else {
            let path = match (what.is_empty(), self.ctx.file) {
                (false, _) => what.to_string(),
                (true, Some(f)) => f.to_string(),
                (true, None) => return Err("E32: No file name".into()),
            };
            let read = self
                .ctx
                .read_file
                .ok_or_else(|| format!("E484: Can't open file {path}: no file access here"))?;
            read(&path)?
        };
        let mut text = text.replace("\r\n", "\n");
        if text.is_empty() {
            return Ok(());
        }
        if !text.ends_with('\n') {
            text.push('\n');
        }
        self.insert_rows_after(line, &text);
        let at = first_non_blank(self.buf, line.min(last_row(self.buf)));
        self.set_carets(vec![at], 0);
        Ok(())
    }

    /// `:{range}!{cmd}`: the rows through the command, its output in their
    /// place.
    fn filter(&mut self, rows: (usize, usize), cmd: &str) -> Result<(), String> {
        let run = self
            .ctx
            .shell
            .ok_or("Shell commands are not available here")?;
        let input = self.rows_text(rows);
        let output = run(cmd, &input)?.replace("\r\n", "\n");
        let b = &*self.buf;
        let edit = if output.is_empty() {
            (rows_range(b, rows.0, rows.1), String::new())
        } else {
            let text = output.strip_suffix('\n').unwrap_or(&output).to_string();
            (line_start(b, rows.0)..line_end(b, rows.1), text)
        };
        self.note_line_undo();
        self.cur.replace_ranges_in_place(self.buf, vec![edit]);
        let at = first_non_blank(self.buf, rows.0.min(last_row(self.buf)));
        self.set_carets(vec![at], 0);
        let n = rows.1 - rows.0 + 1;
        if n > 2 {
            self.out
                .push(Effect::Message(format!("{n} lines filtered")));
        }
        Ok(())
    }

    /// `:source {file}`: a file's lines as ex commands, read through the
    /// app. A `:source` inside it whose file cannot be read is passed over.
    fn source_file(&mut self, path: &str) -> Result<(), String> {
        if path.is_empty() {
            return Err("E471: Argument required".into());
        }
        let nested = self.vim.source_depth > 0;
        let text = match self.ctx.read_file {
            Some(read) => read(path),
            None => Err(format!("E484: Can't open file {path}: no file access here")),
        };
        let text = match text {
            Ok(t) => t,
            Err(_) if nested => return Ok(()),
            Err(e) => return Err(e),
        };
        if self.vim.source_depth >= 20 {
            return Err("E169: Command too recursive".into());
        }
        self.vim.source_depth += 1;
        let errors = run_script(&text, &mut |line| self.ex_line(line));
        self.vim.source_depth -= 1;
        if !errors.is_empty() {
            self.error(errors.join("\n"));
        }
        Ok(())
    }

    /// `:d x 3`: the register and the count, the rows the count makes.
    fn reg_and_count(
        &self,
        arg: &str,
        rows: (usize, usize),
    ) -> Result<(Option<char>, (usize, usize)), String> {
        let mut chars = arg.chars().peekable();
        let mut reg = None;
        if let Some(&c) = chars.peek() {
            if !c.is_ascii_digit() {
                reg = Some(c);
                chars.next();
            }
        }
        let rest: String = chars.collect();
        let rows = match rest.trim().parse::<usize>() {
            Ok(n) if n > 0 => (rows.1, (rows.1 + n - 1).min(last_row(self.buf))),
            Ok(_) => return Err("E939: Positive count required".into()),
            Err(_) if rest.trim().is_empty() => rows,
            Err(_) => return Err("E488: Trailing characters".into()),
        };
        Ok((reg, rows))
    }

    /// Rows `first..=last` as a register's rows text.
    fn rows_text(&self, (first, last): (usize, usize)) -> String {
        let b = &*self.buf;
        let mut t = b.slice(line_start(b, first)..line_with_break(b, last).end);
        if !t.ends_with('\n') {
            t.push('\n');
        }
        t
    }

    /// Puts `text` (whole rows, each ending in a break) after line `line`
    /// (1-based; 0 is above the first).
    fn insert_rows_after(&mut self, line: usize, text: &str) {
        let b = &*self.buf;
        let edit = if line == 0 {
            (0..0, text.to_string())
        } else {
            let end = line_with_break(b, line - 1).end;
            if end == b.len_chars() && !(end > 0 && ch(b, end - 1) == '\n') {
                (
                    end..end,
                    format!("\n{}", text.strip_suffix('\n').unwrap_or(text)),
                )
            } else {
                (end..end, text.to_string())
            }
        };
        self.cur.replace_ranges_in_place(self.buf, vec![edit]);
    }

    /// `:normal` keys at the caret, through the mappings unless `:normal!`,
    /// ending back in normal mode.
    fn normal(&mut self, keys: &[Key], remap: bool) {
        self.failed = false;
        if remap {
            self.play_mapped(keys);
        } else {
            self.play(keys);
        }
        if self.view.mode != Mode::Normal || !self.view.pending.is_empty() {
            self.view.pending.clear();
            self.key(Key::esc());
            if self.view.mode == Mode::CommandLine {
                self.key(Key::esc());
            }
        }
        self.failed = false;
    }

    /// Runs `f` with the caret at each of `starts` (row starts), followed
    /// through the edits each run makes; a row deleted on the way is left.
    fn each_line(&mut self, starts: Vec<usize>, mut f: impl FnMut(&mut Self)) {
        let mut starts = starts;
        let mut gone = vec![false; starts.len()];
        for k in 0..starts.len() {
            if gone[k] {
                continue;
            }
            let at = starts[k].min(self.buf.len_chars());
            let at = line_start(self.buf, row_of(self.buf, at));
            self.set_carets(vec![at], 0);
            let version = self.buf.version();
            f(self);
            if let Some(edits) = self.buf.edits_since(version) {
                for e in edits {
                    for (j, s) in starts.iter_mut().enumerate().skip(k + 1) {
                        if e.new_len == 0 && e.offset <= *s && *s < e.offset + e.old_len {
                            gone[j] = true;
                        }
                        *s = e.adjust(*s);
                    }
                }
            }
            self.view.confirm = None;
        }
    }

    fn global(&mut self, rows: (usize, usize), rest: &str, invert: bool) -> Result<(), String> {
        let s: Vec<char> = rest.chars().collect();
        let delim = *s.first().ok_or("E476: Invalid command")?;
        if delim.is_alphanumeric() || delim == '"' || delim == '|' || delim == '\\' {
            return Err("E146: Regular expressions can't be delimited by letters".into());
        }
        let mut k = 1;
        let mut pat = String::new();
        while k < s.len() && s[k] != delim {
            if s[k] == '\\' && k + 1 < s.len() {
                if s[k + 1] != delim {
                    pat.push('\\');
                }
                pat.push(s[k + 1]);
                k += 2;
                continue;
            }
            pat.push(s[k]);
            k += 1;
        }
        let command: String = s
            .get(k + 1..)
            .map(|c| c.iter().collect())
            .unwrap_or_default();
        let command = if command.trim().is_empty() {
            "p".to_string()
        } else {
            command
        };
        let pat = if pat.is_empty() {
            self.vim
                .last_search
                .as_ref()
                .map(|s| s.pattern.clone())
                .ok_or("E35: No previous regular expression")?
        } else {
            pat
        };
        let re = compile(&self.vim.options, &pat, false)?;
        self.set_search(&pat, true, SearchOffset::default());
        let b = &*self.buf;
        let starts: Vec<usize> = (rows.0..=rows.1)
            .filter(|&r| re.is_match(&b.line(r)) != invert)
            .map(|r| line_start(b, r))
            .collect();
        if starts.is_empty() {
            return Err(format!("E486: Pattern not found: {pat}"));
        }
        let mut printed = Vec::new();
        self.each_line(starts, |ex| {
            let before = ex.out.len();
            if let Err(e) = ex.ex_line(&command) {
                ex.out.push(Effect::Error(e));
            }
            // `:g/x/p` prints one table, not a message per row.
            let mut kept = Vec::new();
            for e in ex.out.drain(before..) {
                match e {
                    Effect::Message(m) => printed.push(m),
                    e => kept.push(e),
                }
            }
            ex.out.extend(kept);
        });
        if !printed.is_empty() {
            self.out.push(Effect::Message(printed.join("\n")));
        }
        Ok(())
    }

    fn sort(&mut self, rows: (usize, usize), reverse: bool, flags: &str) -> Result<(), String> {
        let ignore_case = flags.contains('i');
        let numeric = flags.contains('n');
        let unique = flags.contains('u');
        if flags.contains('/') {
            return Err("sort with a pattern is not supported".into());
        }
        let b = &*self.buf;
        let mut lines: Vec<String> = (rows.0..=rows.1).map(|r| b.line(r)).collect();
        let number = |l: &str| -> Option<i64> {
            let start = l.find(|c: char| c.is_ascii_digit())?;
            let neg = start > 0 && l.as_bytes()[start - 1] == b'-';
            let digits: String = l[start..]
                .chars()
                .take_while(|c| c.is_ascii_digit())
                .collect();
            digits.parse::<i64>().ok().map(|n| if neg { -n } else { n })
        };
        if numeric {
            lines.sort_by_key(|l| number(l).map_or((0, 0), |n| (1, n)));
        } else if ignore_case {
            lines.sort_by_key(|l| l.to_lowercase());
        } else {
            lines.sort();
        }
        if reverse {
            lines.reverse();
        }
        if unique {
            lines.dedup_by(|a, b| {
                if ignore_case {
                    a.to_lowercase() == b.to_lowercase()
                } else {
                    a == b
                }
            });
        }
        let range = line_start(b, rows.0)..line_end(b, rows.1);
        self.cur
            .replace_ranges_in_place(self.buf, vec![(range, lines.join("\n"))]);
        let at = line_start(self.buf, rows.0);
        self.set_carets(vec![at], 0);
        Ok(())
    }

    // ---- :substitute -----------------------------------------------------

    fn substitute(&mut self, rows: (usize, usize), arg: &str) -> Result<(), String> {
        let s: Vec<char> = arg.trim_start().chars().collect();
        let last = self.vim.last_sub.clone().unwrap_or_default();
        let (pattern, replacement, flags_text) = match s.first() {
            Some(&d) if !d.is_alphanumeric() && !matches!(d, ' ' | '"' | '|' | '\\' | '&') => {
                let mut parts = vec![String::new()];
                let mut k = 1;
                while k < s.len() && parts.len() < 3 {
                    let c = s[k];
                    if c == '\\' && k + 1 < s.len() {
                        if s[k + 1] == d {
                            parts.last_mut().unwrap().push(d);
                        } else {
                            parts.last_mut().unwrap().push('\\');
                            parts.last_mut().unwrap().push(s[k + 1]);
                        }
                        k += 2;
                        continue;
                    }
                    if c == d {
                        parts.push(String::new());
                        k += 1;
                        continue;
                    }
                    parts.last_mut().unwrap().push(c);
                    k += 1;
                }
                let flags: String = s.get(k..).map(|c| c.iter().collect()).unwrap_or_default();
                let pattern = parts[0].clone();
                let replacement = parts.get(1).cloned().unwrap_or_default();
                let flags = if parts.len() >= 3 || !flags.is_empty() {
                    flags
                } else {
                    String::new()
                };
                (Some(pattern), replacement, flags)
            }
            _ => (
                last.pattern.clone(),
                last.replacement.clone(),
                s.iter().collect::<String>(),
            ),
        };
        let mut flags = flags_text.trim().to_string();
        if let Some(rest) = flags.strip_prefix('&') {
            flags = format!("{}{rest}", last.flags);
        }
        // `~` in the replacement is the last replacement.
        let mut rep = String::new();
        let mut chars = replacement.chars().peekable();
        while let Some(c) = chars.next() {
            match c {
                '\\' => {
                    rep.push('\\');
                    if let Some(n) = chars.next() {
                        rep.push(n);
                    }
                }
                '~' => rep.push_str(&last.replacement),
                c => rep.push(c),
            }
        }
        let pattern = match pattern.filter(|p| !p.is_empty()) {
            Some(p) => p,
            None => self
                .vim
                .last_search
                .as_ref()
                .map(|s| s.pattern.clone())
                .ok_or("E35: No previous regular expression")?,
        };
        self.vim.last_sub = Some(LastSub {
            pattern: Some(pattern.clone()),
            replacement: rep.clone(),
            flags: flags
                .chars()
                .filter(|c| !c.is_ascii_digit() && *c != ' ')
                .collect(),
        });
        self.set_search(&pattern, true, SearchOffset::default());
        let count: Option<usize> = flags
            .chars()
            .filter(|c| c.is_ascii_digit())
            .collect::<String>()
            .parse()
            .ok();
        let rows = match count {
            Some(n) if n > 0 => (rows.1, (rows.1 + n - 1).min(last_row(self.buf))),
            _ => rows,
        };
        let global = flags.contains('g');
        let mut options = self.vim.options.clone();
        if flags.contains('i') {
            options.ignorecase = true;
            options.smartcase = false;
        }
        if flags.contains('I') {
            options.ignorecase = false;
        }
        let re = compile(&options, &pattern, false)?;
        let b = &*self.buf;
        if flags.contains('c') {
            self.view.confirm = Some(Confirm {
                regex: re,
                replacement: rep,
                global,
                from: line_start(b, rows.0),
                end: line_end(b, rows.1),
                current: None,
                count: 0,
                depth: self.buf.undo_depth(),
            });
            self.confirm_next();
            return Ok(());
        }
        let text = b.text();
        let mut edits: Vec<(Range<usize>, String)> = Vec::new();
        let mut lines = std::collections::BTreeSet::new();
        let mut last_end = 0usize;
        for row in rows.0..=rows.1 {
            let start = b.line_to_byte(row);
            let end = b.char_to_byte(line_end(b, row));
            let mut pos = start.max(last_end);
            while pos <= end {
                let Some(caps) = re.captures_at(&text, pos) else {
                    break;
                };
                let m = caps.get(0).unwrap();
                if m.start() > end {
                    break;
                }
                let new = expand(&rep, &caps);
                edits.push((b.byte_to_char(m.start())..b.byte_to_char(m.end()), new));
                lines.insert(row);
                last_end = m.end();
                if !global {
                    break;
                }
                pos = if m.end() == m.start() {
                    m.end() + text[m.end()..].chars().next().map_or(1, char::len_utf8)
                } else {
                    m.end()
                };
                if m.end() > end {
                    break;
                }
            }
        }
        if edits.is_empty() {
            if flags.contains('e') {
                return Ok(());
            }
            return Err(format!("E486: Pattern not found: {pattern}"));
        }
        let n = edits.len();
        if flags.contains('n') {
            self.out.push(Effect::Message(format!(
                "{n} match{} on {} line{}",
                if n == 1 { "" } else { "es" },
                lines.len(),
                if lines.len() == 1 { "" } else { "s" }
            )));
            return Ok(());
        }
        let last_start = edits.last().unwrap().0.start + edits.last().unwrap().1.chars().count();
        let delta: isize = edits[..n - 1]
            .iter()
            .map(|(r, t)| t.chars().count() as isize - r.len() as isize)
            .sum();
        self.note_line_undo();
        self.cur.replace_ranges_in_place(self.buf, edits);
        let at = (last_start as isize + delta).max(0) as usize;
        let row = row_of(self.buf, at);
        let at = first_non_blank(self.buf, row);
        self.set_carets(vec![at], 0);
        if lines.len() > 2 {
            self.out.push(Effect::Message(format!(
                "{n} substitutions on {} lines",
                lines.len()
            )));
        }
        Ok(())
    }

    fn confirm_next(&mut self) {
        let Some(c) = &mut self.view.confirm else {
            return;
        };
        let b = &*self.buf;
        let text = b.text();
        let from = b.char_to_byte(c.from.min(b.len_chars()));
        let end = b.char_to_byte(c.end.min(b.len_chars()));
        let found = (from <= end)
            .then(|| c.regex.find_at(&text, from))
            .flatten()
            .filter(|m| m.start() <= end);
        match found {
            Some(m) => {
                let range = b.byte_to_char(m.start())..b.byte_to_char(m.end());
                let at = range.start;
                c.current = Some(range);
                self.set_carets(vec![clamp_normal(self.buf, at)], 0);
            }
            None => self.confirm_end(),
        }
    }

    fn confirm_end(&mut self) {
        if let Some(c) = self.view.confirm.take() {
            self.buf.merge_undo_steps(c.depth);
            if c.count > 2 {
                self.out
                    .push(Effect::Message(format!("{} substitutions", c.count)));
            }
        }
        self.view.mode = Mode::Normal;
        self.clamp_carets();
    }

    /// Replaces the match in question, moving on past it.
    fn confirm_replace(&mut self) {
        let Some(c) = &mut self.view.confirm else {
            return;
        };
        let Some(range) = c.current.take() else {
            return;
        };
        let b = &*self.buf;
        let text = b.text();
        let byte = b.char_to_byte(range.start);
        let Some(caps) = c.regex.captures_at(&text, byte) else {
            return;
        };
        let new = expand(&c.replacement, &caps);
        let new_len = new.chars().count();
        let delta = new_len as isize - range.len() as isize;
        c.end = (c.end as isize + delta).max(0) as usize;
        c.count += 1;
        let global = c.global;
        let after = range.start + new_len;
        self.cur
            .replace_ranges_in_place(self.buf, vec![(range.clone(), new)]);
        let b = &*self.buf;
        let next = if global {
            if range.is_empty() {
                after + 1
            } else {
                after
            }
        } else {
            line_with_break(b, row_of(b, after)).end
        };
        if let Some(c) = &mut self.view.confirm {
            c.from = next;
        }
    }

    pub fn confirm_key(&mut self, key: Key) -> bool {
        match key.plain() {
            Some('y') => {
                self.confirm_replace();
                self.confirm_next();
            }
            Some('l') => {
                self.confirm_replace();
                self.confirm_end();
            }
            Some('a') => {
                while self
                    .view
                    .confirm
                    .as_ref()
                    .is_some_and(|c| c.current.is_some())
                {
                    self.confirm_replace();
                    self.confirm_next();
                }
            }
            Some('n') => {
                if let Some(c) = &mut self.view.confirm {
                    if let Some(r) = c.current.take() {
                        let b = &*self.buf;
                        c.from = if c.global {
                            if r.is_empty() {
                                r.end + 1
                            } else {
                                r.end
                            }
                        } else {
                            line_with_break(b, row_of(b, r.start)).end
                        };
                    }
                }
                self.confirm_next();
            }
            Some('q') => self.confirm_end(),
            _ if key.is_escape() => self.confirm_end(),
            _ if key.is_ctrl('e') => self.out.push(Effect::Scroll(1)),
            _ if key.is_ctrl('y') => self.out.push(Effect::Scroll(-1)),
            _ => {}
        }
        true
    }
}

// ---- what needs no editor: a vimrc's commands --------------------------------

/// How `:set` changes an option.
#[derive(Clone, Copy, PartialEq, Eq)]
enum OptKind {
    Bool,
    Number,
    /// A comma list of flags (`whichwrap`).
    Flags,
    Clipboard,
    /// The document's own (`expandtab`), not there without one.
    IndentBool,
    IndentNumber,
    /// Vim's or IdeaVim's, of no use in WEEP: taken and dropped.
    Ignored,
}

/// The options `:set` knows: full name, short name, kind.
const OPTIONS: &[(&str, &str, OptKind)] = &[
    ("ignorecase", "ic", OptKind::Bool),
    ("smartcase", "scs", OptKind::Bool),
    ("hlsearch", "hls", OptKind::Bool),
    ("incsearch", "is", OptKind::Bool),
    ("wrapscan", "ws", OptKind::Bool),
    ("number", "nu", OptKind::Bool),
    ("relativenumber", "rnu", OptKind::Bool),
    ("timeout", "to", OptKind::Bool),
    ("surround", "", OptKind::Bool),
    ("commentary", "", OptKind::Bool),
    ("highlightedyank", "", OptKind::Bool),
    ("textwidth", "tw", OptKind::Number),
    ("scrolloff", "so", OptKind::Number),
    ("timeoutlen", "tm", OptKind::Number),
    ("whichwrap", "ww", OptKind::Flags),
    ("clipboard", "cb", OptKind::Clipboard),
    ("expandtab", "et", OptKind::IndentBool),
    ("shiftwidth", "sw", OptKind::IndentNumber),
    ("tabstop", "ts", OptKind::IndentNumber),
    ("softtabstop", "sts", OptKind::IndentNumber),
];

/// Options a vimrc sets that WEEP has no use for: Vim's own and IdeaVim's
/// switches, taken without an error.
const IGNORED_OPTIONS: &[&str] = &[
    "compatible",
    "cp",
    "hidden",
    "hid",
    "backspace",
    "bs",
    "encoding",
    "enc",
    "fileencoding",
    "fenc",
    "fileencodings",
    "fencs",
    "fileformat",
    "ff",
    "fileformats",
    "ffs",
    "mouse",
    "showcmd",
    "sc",
    "showmode",
    "smd",
    "ruler",
    "ru",
    "laststatus",
    "ls",
    "wildmenu",
    "wmnu",
    "wildmode",
    "wim",
    "history",
    "hi",
    "undolevels",
    "ul",
    "autoindent",
    "ai",
    "smartindent",
    "si",
    "cindent",
    "cin",
    "background",
    "bg",
    "termguicolors",
    "tgc",
    "cursorline",
    "cul",
    "cursorcolumn",
    "cuc",
    "list",
    "listchars",
    "lcs",
    "wrap",
    "linebreak",
    "lbr",
    "belloff",
    "bo",
    "visualbell",
    "vb",
    "errorbells",
    "eb",
    "updatetime",
    "ut",
    "signcolumn",
    "scl",
    "splitbelow",
    "sb",
    "splitright",
    "spr",
    "backup",
    "bk",
    "writebackup",
    "wb",
    "swapfile",
    "swf",
    "undofile",
    "udf",
    "autoread",
    "ar",
    "showmatch",
    "sm",
    "matchpairs",
    "mps",
    "sidescrolloff",
    "siso",
    "ttimeout",
    "ttimeoutlen",
    "ttm",
    "lazyredraw",
    "lz",
    "title",
    "shortmess",
    "shm",
    "completeopt",
    "cot",
    "startofline",
    "sol",
    "gdefault",
    "gd",
    "magic",
    "nrformats",
    "nf",
    "keymodel",
    "km",
    "selection",
    "sel",
    "selectmode",
    "slm",
    "virtualedit",
    "ve",
    "matchtime",
    "mat",
    "colorcolumn",
    "cc",
    "foldmethod",
    "fdm",
    "foldlevel",
    "fdl",
    "foldenable",
    "fen",
    "conceallevel",
    "cole",
    "spell",
    "spelllang",
    "spl",
    "guifont",
    "gfn",
    "guicursor",
    "gcr",
    "shell",
    "sh",
    "ideajoin",
    "idearefactormode",
    "ideaput",
    "ideamarks",
    "ideastatusicon",
    "ideawrite",
    "ideavimsupport",
    "ideaglobalmode",
    "ideacopypreprocess",
    "ideatracetime",
    "lookupkeys",
    "visualdelay",
    "NERDTree",
    "easymotion",
    "multiple-cursors",
    "argtextobj",
    "exchange",
    "ReplaceWithRegister",
    "textobj-entire",
    "textobj-indent",
    "sneak",
    "which-key",
    "matchit",
    "quickscope",
    "mini-ai",
    "peekaboo",
    "functiontextobj",
    "dial",
];

fn option(name: &str) -> Option<(&'static str, OptKind)> {
    if let Some(&(full, _, kind)) = OPTIONS
        .iter()
        .find(|(full, short, _)| *full == name || (!short.is_empty() && *short == name))
    {
        return Some((full, kind));
    }
    IGNORED_OPTIONS
        .iter()
        .find(|n| **n == name)
        .map(|n| (*n, OptKind::Ignored))
}

/// `:set`'s items, split at white space but for `\ `, up to a `"` comment.
fn set_items(arg: &str) -> Vec<String> {
    let mut items = Vec::new();
    let mut item = String::new();
    let mut chars = arg.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\\' if chars.peek().is_some_and(|n| *n == ' ' || *n == '\\') => {
                item.push(chars.next().unwrap());
            }
            ' ' | '\t' => {
                if !item.is_empty() {
                    items.push(std::mem::take(&mut item));
                }
            }
            '"' if item.is_empty() => break,
            c => item.push(c),
        }
    }
    if !item.is_empty() {
        items.push(item);
    }
    items
}

/// `whichwrap`'s flags, each once, in the order given.
fn flags(value: &str) -> Result<Vec<char>, String> {
    let mut out = Vec::new();
    for c in value.chars().filter(|c| *c != ',') {
        if !"bshl<>[]~".contains(c) {
            return Err(format!("E474: Invalid argument: whichwrap={value}"));
        }
        if !out.contains(&c) {
            out.push(c);
        }
    }
    Ok(out)
}

fn join_flags(f: &[char]) -> String {
    f.iter().map(char::to_string).collect::<Vec<_>>().join(",")
}

/// Whether an ex command ends at a `|`, the next command after it: the
/// ones a vimrc chains (`:nmap a b | nmap c d`), not `:normal`, `:g` or
/// `:s`, whose `|` is their own.
pub(crate) fn sees_bar(name: &str) -> bool {
    let is = |full: &str, min: usize| name.len() >= min && full.starts_with(name);
    crate::mapping::is_map_command(name)
        || is("set", 2)
        || is("let", 3)
        || is("source", 2)
        || name == "Plug"
}

/// A command and what follows its first `|` (a `\|` or Ctrl+V `|` is no
/// end).
pub(crate) fn split_bar(text: &str) -> (&str, Option<&str>) {
    let mut chars = text.char_indices();
    while let Some((i, c)) = chars.next() {
        match c {
            '\\' | '\u{16}' => {
                chars.next();
            }
            '|' => return (&text[..i], Some(&text[i + 1..])),
            _ => {}
        }
    }
    (text, None)
}

/// A Vim script string (`"\<Space>"`, `','`) as keys: a double-quoted
/// one with its escapes, `\<...>` a key's name; a single-quoted one as it
/// is.
fn script_string(value: &str) -> Result<Vec<Key>, String> {
    let v = value.trim();
    let mut chars = v.chars();
    let bad = || format!("E15: Invalid expression: \"{v}\"");
    let mut keys = Vec::new();
    match chars.next() {
        Some('\'') => loop {
            match chars.next() {
                Some('\'') => {
                    if chars.clone().next() == Some('\'') {
                        chars.next();
                        keys.push(Key::char('\''));
                    } else {
                        return Ok(keys);
                    }
                }
                Some(c) => keys.push(Key::char(c)),
                None => return Err(bad()),
            }
        },
        Some('"') => loop {
            match chars.next() {
                Some('"') => return Ok(keys),
                Some('\\') => match chars.next() {
                    Some('<') => {
                        let rest = chars.as_str();
                        let end = rest.find('>').ok_or_else(bad)?;
                        keys.extend(crate::key::parse_keys(&format!("<{}>", &rest[..end])));
                        chars = rest[end + 1..].chars();
                    }
                    Some('n') => keys.push(Key::ctrl('j')),
                    Some('r') => keys.push(Key::named(KeyCode::Enter)),
                    Some('t') => keys.push(Key::named(KeyCode::Tab)),
                    Some('e') => keys.push(Key::esc()),
                    Some(c) => keys.push(Key::char(c)),
                    None => return Err(bad()),
                },
                Some(c) => keys.push(Key::char(c)),
                None => return Err(bad()),
            }
        },
        _ => Err(bad()),
    }
}

/// A vimrc's lines run one by one through `run`, `"line N: message"` for
/// each that fails. Comments, blank lines and what WEEP has no use for are
/// passed over: `if` and `function` blocks, `augroup` blocks, `syntax`,
/// `filetype`, `colorscheme`, `autocmd`, `call plug#...`. A line starting
/// with `\` goes on the one before.
pub(crate) fn run_script(
    text: &str,
    run: &mut dyn FnMut(&str) -> Result<(), String>,
) -> Vec<String> {
    let mut lines: Vec<(usize, String)> = Vec::new();
    for (n, raw) in text.lines().enumerate() {
        let raw = raw.trim_end_matches('\r');
        if let Some(more) = raw.trim_start().strip_prefix('\\') {
            if let Some((_, last)) = lines.last_mut() {
                last.push_str(more);
                continue;
            }
        }
        lines.push((n + 1, raw.to_string()));
    }
    let is = |word: &str, full: &str, min: usize| word.len() >= min && full.starts_with(word);
    let mut errors = Vec::new();
    let mut depth = 0usize;
    let mut augroup = false;
    for (n, line) in lines {
        let t = line.trim_start_matches([' ', '\t', ':']);
        if t.is_empty() || t.starts_with('"') {
            continue;
        }
        let word: String = t.chars().take_while(|c| c.is_ascii_alphabetic()).collect();
        let arg = t[word.len()..].trim_start_matches('!').trim();
        let opens = word == "if"
            || is(&word, "while", 2)
            || word == "for"
            || is(&word, "function", 2)
            || word == "try";
        let closes = word.starts_with("en")
            && ["endif", "endwhile", "endfor", "endfunction", "endtry"]
                .iter()
                .any(|f| f.starts_with(word.as_str()));
        if augroup {
            if is(&word, "augroup", 3) && arg.eq_ignore_ascii_case("end") {
                augroup = false;
            }
            continue;
        }
        if depth > 0 {
            if opens {
                depth += 1;
            } else if closes {
                depth -= 1;
            }
            continue;
        }
        if opens {
            depth = 1;
            continue;
        }
        if is(&word, "augroup", 3) {
            augroup = !arg.eq_ignore_ascii_case("end");
            continue;
        }
        let quiet = is(&word, "syntax", 2)
            || is(&word, "filetype", 5)
            || is(&word, "colorscheme", 4)
            || is(&word, "autocmd", 2)
            || is(&word, "highlight", 2)
            || is(&word, "runtime", 2)
            || is(&word, "packadd", 2)
            || is(&word, "scriptencoding", 7)
            || is(&word, "echo", 2)
            || is(&word, "echomsg", 5)
            || word == "sethandler"
            || (is(&word, "call", 3) && (arg.starts_with("plug#") || arg.starts_with("vundle#")));
        if quiet {
            continue;
        }
        if let Err(e) = run(t) {
            errors.push(format!("line {n}: {e}"));
        }
    }
    errors
}

impl Vim {
    /// The ex commands that need no editor (the map commands, `:set`,
    /// `:let`, `Plug`), if `name` is one; `indent` is the document's,
    /// when there is one.
    pub(crate) fn free_command(
        &mut self,
        name: &str,
        bang: bool,
        arg: &str,
        indent: Option<&mut Indent>,
        out: &mut Vec<Effect>,
    ) -> Option<Result<(), String>> {
        if let Some(done) = self.map_command(name, bang, arg, out) {
            return Some(done);
        }
        let is = |full: &str, min: usize| name.len() >= min && full.starts_with(name);
        Some(match () {
            _ if is("set", 2) => self.set_options(arg, indent, out),
            _ if is("let", 3) => self.let_command(arg),
            _ if name == "Plug" || name == "Plugin" => {
                let o = &mut self.options;
                if arg.contains("vim-surround") {
                    o.surround = true;
                }
                if arg.contains("vim-commentary") {
                    o.commentary = true;
                }
                if arg.contains("vim-highlightedyank") {
                    o.highlightedyank = true;
                }
                Ok(())
            }
            _ => return None,
        })
    }

    /// One line of [`Vim::source`], with no editor.
    pub(crate) fn vimrc_line(&mut self, line: &str, out: &mut Vec<Effect>) -> Result<(), String> {
        let s: Vec<char> = line.trim_start_matches([' ', ':', '\t']).chars().collect();
        let mut i = 0;
        while s.get(i).is_some_and(|c| c.is_ascii_alphabetic()) {
            i += 1;
        }
        let name: String = s[..i].iter().collect();
        let bang = s.get(i) == Some(&'!') && !name.is_empty();
        if bang {
            i += 1;
        }
        let rest: String = s[i..].iter().collect();
        let (rest, next) = if sees_bar(&name) {
            split_bar(&rest)
        } else {
            (rest.as_str(), None)
        };
        let is = |full: &str, min: usize| name.len() >= min && full.starts_with(name.as_str());
        if is("source", 2) {
            return Err(format!(
                "E484: Can't open file {}: a vimrc read alone has no file access",
                rest.trim()
            ));
        }
        match self.free_command(&name, bang, rest, None, out) {
            Some(done) => done?,
            None => {
                return Err(format!(
                    "E492: Not a command without an editor: {}",
                    line.trim()
                ))
            }
        }
        match next {
            Some(next) => self.vimrc_line(next, out),
            None => Ok(()),
        }
    }

    /// `:let mapleader = ","`, `:let maplocalleader`, `:let @a = "..."`;
    /// any other variable is taken and dropped.
    fn let_command(&mut self, arg: &str) -> Result<(), String> {
        let Some((target, value)) = arg.split_once('=') else {
            return Ok(());
        };
        let target = target.trim();
        if target.ends_with(['+', '-', '.', '*', '/', '%']) {
            return Ok(());
        }
        let name = target.strip_prefix("g:").unwrap_or(target);
        match name {
            "mapleader" => self.mappings.leader = Some(script_string(value)?),
            "maplocalleader" => self.mappings.local_leader = Some(script_string(value)?),
            _ if target.starts_with('@') && target.chars().count() == 2 => {
                let r = target.chars().nth(1).unwrap();
                let text = crate::key::keys_to_register(&script_string(value)?);
                if r == '/' {
                    let forward = self.last_search.as_ref().is_none_or(|s| s.forward);
                    self.last_search = Some(LastSearch {
                        pattern: text.clone(),
                        forward,
                        offset: SearchOffset::default(),
                    });
                }
                if !(Registers::writable(r) || matches!(r, '/' | ':')) || matches!(r, '+' | '*') {
                    return Err(format!("E354: Invalid register name: '{r}'"));
                }
                self.registers.set(r, Register::chars(text));
            }
            _ => {}
        }
        Ok(())
    }

    /// The search highlight's effect, with `hlsearch`.
    pub(crate) fn highlight_effect(&self, out: &mut Vec<Effect>) {
        if !self.options.hlsearch {
            return;
        }
        let Some(s) = &self.last_search else {
            return;
        };
        if let Ok(p) = crate::pattern::translate(&s.pattern) {
            let o = &self.options;
            let case_sensitive = match p.case {
                Some(c) => c,
                None => !o.ignorecase || (o.smartcase && p.has_upper),
            };
            out.push(Effect::SearchHighlight(Some(SearchHighlight {
                regex: p.source,
                case_sensitive,
            })));
        }
    }

    /// `:set`: with no argument the options as they are, else each item:
    /// `name`, `noname`, `invname`, `name!`, `name?`, `name&`, `name=v`,
    /// `name+=v`, `name-=v`, `name^=v`.
    pub(crate) fn set_options(
        &mut self,
        arg: &str,
        mut indent: Option<&mut Indent>,
        out: &mut Vec<Effect>,
    ) -> Result<(), String> {
        let items = set_items(arg);
        if items.is_empty() {
            let o = &self.options;
            let flag = |on: bool, name: &str| {
                if on {
                    name.to_string()
                } else {
                    format!("no{name}")
                }
            };
            let mut text = vec![
                flag(o.hlsearch, "hlsearch"),
                flag(o.ignorecase, "ignorecase"),
                flag(o.incsearch, "incsearch"),
                flag(o.smartcase, "smartcase"),
                flag(o.wrapscan, "wrapscan"),
                format!("textwidth={}", o.textwidth),
            ];
            if let Some(i) = &indent {
                text.push(format!("shiftwidth={}", i.width));
                text.push(flag(!i.use_tabs, "expandtab"));
            }
            text.extend([
                flag(o.number, "number"),
                flag(o.relativenumber, "relativenumber"),
                format!("scrolloff={}", o.scrolloff),
                format!("whichwrap={}", o.whichwrap),
                flag(o.timeout, "timeout"),
                format!("timeoutlen={}", o.timeoutlen),
            ]);
            out.push(Effect::Message(text.join("  ")));
            return Ok(());
        }
        for item in items {
            self.set_option(&item, indent.as_deref_mut(), out)?;
        }
        Ok(())
    }

    fn set_option(
        &mut self,
        item: &str,
        indent: Option<&mut Indent>,
        out: &mut Vec<Effect>,
    ) -> Result<(), String> {
        let (lhs, op, value) = match item.find(['=', ':']) {
            Some(at) => {
                let (n, v) = (&item[..at], &item[at + 1..]);
                match n.chars().last() {
                    Some(c @ ('+' | '-' | '^')) => (&n[..n.len() - 1], Some(c), Some(v)),
                    _ => (n, None, Some(v)),
                }
            }
            None => (item, None, None),
        };
        let query = lhs.ends_with('?');
        let mut name = lhs.trim_end_matches('?');
        let reset = name.ends_with('&') || name.ends_with("&vim");
        name = name.trim_end_matches("&vim").trim_end_matches('&');
        let mut toggle = name.ends_with('!');
        name = name.trim_end_matches('!');
        if option(name).is_none() {
            if let Some(n) = name.strip_prefix("inv") {
                toggle = true;
                name = n;
            }
        }
        let (full, kind, on) = match option(name) {
            Some((full, kind)) => (full, kind, true),
            None => match name.strip_prefix("no").and_then(option) {
                Some((full, kind)) => (full, kind, false),
                None => return Err(format!("E518: Unknown option: {name}")),
            },
        };
        let bool_kind = matches!(kind, OptKind::Bool | OptKind::IndentBool);
        if (!on || toggle) && !bool_kind && kind != OptKind::Ignored {
            return Err(format!("E474: Invalid argument: {item}"));
        }
        if value.is_some() && bool_kind {
            return Err(format!("E474: Invalid argument: {item}"));
        }
        let default = Options::default();
        let o = &mut self.options;
        let shown = match kind {
            OptKind::Ignored => return Ok(()),
            OptKind::Bool => {
                let (slot, def) = match full {
                    "ignorecase" => (&mut o.ignorecase, default.ignorecase),
                    "smartcase" => (&mut o.smartcase, default.smartcase),
                    "hlsearch" => (&mut o.hlsearch, default.hlsearch),
                    "incsearch" => (&mut o.incsearch, default.incsearch),
                    "wrapscan" => (&mut o.wrapscan, default.wrapscan),
                    "number" => (&mut o.number, default.number),
                    "relativenumber" => (&mut o.relativenumber, default.relativenumber),
                    "timeout" => (&mut o.timeout, default.timeout),
                    "surround" => (&mut o.surround, default.surround),
                    "commentary" => (&mut o.commentary, default.commentary),
                    _ => (&mut o.highlightedyank, default.highlightedyank),
                };
                if query {
                    let m = if *slot {
                        full.to_string()
                    } else {
                        format!("no{full}")
                    };
                    out.push(Effect::Message(m));
                    return Ok(());
                }
                *slot = if reset {
                    def
                } else if toggle {
                    !*slot
                } else {
                    on
                };
                slot.to_string()
            }
            OptKind::IndentBool => {
                let Some(indent) = indent else {
                    return Ok(());
                };
                if query {
                    let m = if indent.use_tabs {
                        "noexpandtab"
                    } else {
                        "expandtab"
                    };
                    out.push(Effect::Message(m.into()));
                    return Ok(());
                }
                if reset {
                    return Ok(());
                }
                indent.use_tabs = if toggle { !indent.use_tabs } else { !on };
                (!indent.use_tabs).to_string()
            }
            OptKind::Number | OptKind::IndentNumber => {
                let current = match full {
                    "textwidth" => o.textwidth as u64,
                    "scrolloff" => o.scrolloff as u64,
                    "timeoutlen" => o.timeoutlen,
                    _ => match &indent {
                        Some(i) => i.width as u64,
                        None => return Ok(()),
                    },
                };
                if query || (value.is_none() && !reset) {
                    out.push(Effect::Message(format!("{full}={current}")));
                    return Ok(());
                }
                let n = if reset {
                    match full {
                        "textwidth" => default.textwidth as u64,
                        "scrolloff" => default.scrolloff as u64,
                        "timeoutlen" => default.timeoutlen,
                        _ => return Ok(()),
                    }
                } else {
                    let v = value.unwrap_or("");
                    let n: u64 = v
                        .parse()
                        .map_err(|_| format!("E521: Number required after =: {item}"))?;
                    match op {
                        Some('+') => current.saturating_add(n),
                        Some('-') => current.saturating_sub(n),
                        Some('^') => current.saturating_mul(n),
                        _ => n,
                    }
                };
                match full {
                    "textwidth" => o.textwidth = n as usize,
                    "scrolloff" => o.scrolloff = n as usize,
                    "timeoutlen" => o.timeoutlen = n,
                    _ => {
                        if let Some(i) = indent {
                            i.width = (n as usize).max(1);
                        }
                    }
                }
                n.to_string()
            }
            OptKind::Flags => {
                if query || (value.is_none() && !reset) {
                    out.push(Effect::Message(format!("whichwrap={}", o.whichwrap)));
                    return Ok(());
                }
                let current = flags(&o.whichwrap).unwrap_or_default();
                let given = flags(value.unwrap_or(""))?;
                let new = if reset {
                    flags(&default.whichwrap).unwrap_or_default()
                } else {
                    match op {
                        Some('+') => {
                            let mut f = current;
                            f.extend(
                                given
                                    .into_iter()
                                    .filter(|c| !f.contains(c))
                                    .collect::<Vec<_>>(),
                            );
                            f
                        }
                        Some('^') => {
                            let mut f = given;
                            f.extend(
                                current
                                    .into_iter()
                                    .filter(|c| !f.contains(c))
                                    .collect::<Vec<_>>(),
                            );
                            f
                        }
                        Some('-') => current.into_iter().filter(|c| !given.contains(c)).collect(),
                        _ => given,
                    }
                };
                o.whichwrap = join_flags(&new);
                o.whichwrap.clone()
            }
            OptKind::Clipboard => {
                if query || value.is_none() {
                    let m = format!(
                        "clipboard={}",
                        if o.clipboard_unnamed { "unnamed" } else { "" }
                    );
                    out.push(Effect::Message(m));
                    return Ok(());
                }
                let v = value.unwrap_or("");
                let named = v.contains("unnamed");
                o.clipboard_unnamed = match op {
                    Some('+') | Some('^') => o.clipboard_unnamed || named,
                    Some('-') => o.clipboard_unnamed && !named,
                    _ => named,
                };
                if op.is_some() {
                    if o.clipboard_unnamed { "unnamed" } else { "" }.to_string()
                } else {
                    v.to_string()
                }
            }
        };
        if full == "hlsearch" {
            if self.options.hlsearch {
                self.highlight = true;
                self.highlight_effect(out);
            } else {
                out.push(Effect::SearchHighlight(None));
            }
        }
        let name = if matches!(full, "tabstop" | "softtabstop") {
            "shiftwidth"
        } else {
            full
        };
        out.push(Effect::OptionSet {
            name: name.to_string(),
            value: shown,
        });
        Ok(())
    }
}

/// A search's pattern and what follows its closing `/` (or `?`).
pub(crate) fn split_search(text: &str, delim: char) -> (String, String) {
    let mut pattern = String::new();
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            if let Some(n) = chars.next() {
                if n != delim {
                    pattern.push('\\');
                }
                pattern.push(n);
            } else {
                pattern.push('\\');
            }
            continue;
        }
        if c == delim {
            return (pattern, chars.collect());
        }
        pattern.push(c);
    }
    (pattern, String::new())
}

/// A search offset: `e`, `e+1`, `s-2`, `b`, `+3`, `-`.
pub(crate) fn parse_offset(text: &str) -> SearchOffset {
    let t = text.trim();
    let number = |s: &str, default: isize| -> isize {
        match s {
            "" => default,
            "+" => 1,
            "-" => -1,
            s => s.trim_start_matches('+').parse().unwrap_or(default),
        }
    };
    if let Some(rest) = t.strip_prefix('e') {
        return SearchOffset {
            end: true,
            chars: number(rest, 0),
            lines: None,
        };
    }
    if let Some(rest) = t.strip_prefix('s').or_else(|| t.strip_prefix('b')) {
        return SearchOffset {
            end: false,
            chars: number(rest, 0),
            lines: None,
        };
    }
    if t.is_empty() {
        return SearchOffset::default();
    }
    SearchOffset {
        end: false,
        chars: 0,
        lines: Some(number(t, 0)),
    }
}

fn push_history(history: &mut Vec<String>, text: &str) {
    history.retain(|h| h != text);
    history.push(text.to_string());
    if history.len() > 200 {
        history.remove(0);
    }
}

/// A Vim replacement with a match's groups: `&` and `\0` the match, `\1`
/// to `\9` the groups, `\r` and `\n` a line break, `\t` a tab, `\u`, `\l`,
/// `\U`, `\L`, `\E` the case of what follows.
pub(crate) fn expand(rep: &str, caps: &regex::Captures) -> String {
    #[derive(Clone, Copy, PartialEq)]
    enum Case {
        None,
        Upper,
        Lower,
    }
    let mut out = String::new();
    let mut one = Case::None;
    let mut all = Case::None;
    let push = |s: &str, one: &mut Case, all: Case, out: &mut String| {
        for c in s.chars() {
            let case = if *one != Case::None { *one } else { all };
            *one = Case::None;
            match case {
                Case::Upper => out.push(crate::normal::upper(c)),
                Case::Lower => out.push(crate::normal::lower(c)),
                Case::None => out.push(c),
            }
        }
    };
    let group = |n: usize| caps.get(n).map(|m| m.as_str()).unwrap_or("");
    let mut chars = rep.chars();
    while let Some(c) = chars.next() {
        match c {
            '\\' => match chars.next() {
                Some(d @ '0'..='9') => {
                    push(group(d as usize - '0' as usize), &mut one, all, &mut out)
                }
                Some('n') | Some('r') => push("\n", &mut one, all, &mut out),
                Some('t') => push("\t", &mut one, all, &mut out),
                Some('u') => one = Case::Upper,
                Some('l') => one = Case::Lower,
                Some('U') => all = Case::Upper,
                Some('L') => all = Case::Lower,
                Some('E') | Some('e') => all = Case::None,
                Some(other) => push(&other.to_string(), &mut one, all, &mut out),
                None => push("\\", &mut one, all, &mut out),
            },
            '&' => push(group(0), &mut one, all, &mut out),
            c => push(&c.to_string(), &mut one, all, &mut out),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replacements() {
        let re = regex::Regex::new("(\\w+) (\\w+)").unwrap();
        let caps = re.captures("hello world").unwrap();
        assert_eq!(expand("\\2 \\1", &caps), "world hello");
        assert_eq!(expand("[&]", &caps), "[hello world]");
        assert_eq!(expand("\\u\\1\\r\\U\\2\\E!", &caps), "Hello\nWORLD!");
        assert_eq!(expand("a\\&b", &caps), "a&b");
    }

    #[test]
    fn searches_and_offsets() {
        assert_eq!(
            split_search("foo\\/bar/e+1", '/'),
            ("foo/bar".into(), "e+1".into())
        );
        assert_eq!(split_search("a\\.b", '/'), ("a\\.b".into(), "".into()));
        assert_eq!(
            parse_offset("e+1"),
            SearchOffset {
                end: true,
                chars: 1,
                lines: None
            }
        );
        assert_eq!(
            parse_offset("b-2"),
            SearchOffset {
                end: false,
                chars: -2,
                lines: None
            }
        );
        assert_eq!(
            parse_offset("+"),
            SearchOffset {
                end: false,
                chars: 0,
                lines: Some(1)
            }
        );
        assert_eq!(
            parse_offset("-3"),
            SearchOffset {
                end: false,
                chars: 0,
                lines: Some(-3)
            }
        );
    }
}
