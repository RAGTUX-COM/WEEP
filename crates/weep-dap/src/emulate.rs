//! Hit counts and log points for an adapter that has neither (the C# and
//! F# pack's rung 4, `docs/csharp.md`: netcoredbg 3.1.3 declares neither
//! `supportsHitConditionalBreakpoints` nor `supportsLogPoints`, and stops
//! at a breakpoint with a `logMessage` or `hitCondition` as at a plain
//! one). The client sends such a breakpoint without what the adapter
//! lacks and does the rest itself, as decision 3 says: it counts the
//! stops, stops only on the hit the condition names, and for a log point
//! evaluates the message's `{expression}`s in the stopped frame, prints
//! the line to the console and lets the thread go on. An adapter that has
//! them gets them untouched.
//!
//! A breakpoint's condition stays the adapter's (netcoredbg has
//! conditions), so a stop is a hit whose condition held: the count is of
//! those, as in the adapters that count themselves.
//!
//! What a hit condition says (WEEP's reading, the operators VS Code's
//! JavaScript debugger takes): a bare number `N` stops on the `N`th hit
//! and on every one after, as lldb-dap's ignore count does (the native
//! adapter's meaning, so one breakpoint means the same under both);
//! `== N` (or `= N`) on the `N`th alone; `> N`, `>= N`, `< N`, `<= N` as
//! written; `% N` on every `N`th. Anything else is not understood: the
//! breakpoint then stops every time and the console says why, once.
//!
//! Plain functions and a table, tested below; `client.rs` drives them.

use crate::Breakpoint;
use serde_json::Value;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// A hit condition as WEEP reads it (module docs).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum HitCondition {
    AtLeast(u64),
    Equal(u64),
    Greater(u64),
    Less(u64),
    LessOrEqual(u64),
    Every(u64),
}

impl HitCondition {
    /// `None` for a text that is none of the forms.
    pub fn parse(text: &str) -> Option<HitCondition> {
        let t = text.trim();
        let (make, rest): (fn(u64) -> HitCondition, &str) = if let Some(r) = t.strip_prefix(">=") {
            (HitCondition::AtLeast, r)
        } else if let Some(r) = t.strip_prefix("<=") {
            (HitCondition::LessOrEqual, r)
        } else if let Some(r) = t.strip_prefix("==") {
            (HitCondition::Equal, r)
        } else if let Some(r) = t.strip_prefix('=') {
            (HitCondition::Equal, r)
        } else if let Some(r) = t.strip_prefix('>') {
            (HitCondition::Greater, r)
        } else if let Some(r) = t.strip_prefix('<') {
            (HitCondition::Less, r)
        } else if let Some(r) = t.strip_prefix('%') {
            (HitCondition::Every, r)
        } else {
            (HitCondition::AtLeast, t)
        };
        let n: u64 = rest.trim().parse().ok()?;
        let condition = make(n);
        // Every 0th hit names none.
        (condition != HitCondition::Every(0)).then_some(condition)
    }

    /// Whether the `hits`th hit (counted from 1) stops.
    pub fn met(self, hits: u64) -> bool {
        match self {
            HitCondition::AtLeast(n) => hits >= n,
            HitCondition::Equal(n) => hits == n,
            HitCondition::Greater(n) => hits > n,
            HitCondition::Less(n) => hits < n,
            HitCondition::LessOrEqual(n) => hits <= n,
            HitCondition::Every(n) => n > 0 && hits.is_multiple_of(n),
        }
    }
}

/// A piece of a log message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Part {
    Text(String),
    /// An expression between braces, evaluated in the stopped frame.
    Expression(String),
}

/// A log message in pieces: `{expression}` (braces inside it counted, so
/// `{new[] {1}.Length}` is one), the rest text; an unclosed `{` is text.
pub(crate) fn log_parts(message: &str) -> Vec<Part> {
    let mut out = Vec::new();
    let mut text = String::new();
    let chars: Vec<char> = message.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '{' {
            let mut depth = 0usize;
            let mut end = None;
            for (j, c) in chars.iter().enumerate().skip(i) {
                match c {
                    '{' => depth += 1,
                    '}' => {
                        depth -= 1;
                        if depth == 0 {
                            end = Some(j);
                            break;
                        }
                    }
                    _ => {}
                }
            }
            if let Some(end) = end {
                let expression: String = chars[i + 1..end].iter().collect();
                if !expression.trim().is_empty() {
                    if !text.is_empty() {
                        out.push(Part::Text(std::mem::take(&mut text)));
                    }
                    out.push(Part::Expression(expression.trim().to_string()));
                    i = end + 1;
                    continue;
                }
            }
        }
        text.push(chars[i]);
        i += 1;
    }
    if !text.is_empty() {
        out.push(Part::Text(text));
    }
    out
}

/// The expressions of a log message's pieces, in order.
pub(crate) fn expressions(parts: &[Part]) -> Vec<String> {
    parts
        .iter()
        .filter_map(|p| match p {
            Part::Expression(e) => Some(e.clone()),
            Part::Text(_) => None,
        })
        .collect()
}

/// The line a log point prints: its pieces with each expression's value
/// (`values` in the order of [`expressions`]; a failed one is its error
/// in angle brackets), and a line end.
pub(crate) fn log_line(parts: &[Part], values: &[Result<String, String>]) -> String {
    let mut out = String::new();
    let mut values = values.iter();
    for part in parts {
        match part {
            Part::Text(t) => out.push_str(t),
            Part::Expression(_) => match values.next() {
                Some(Ok(v)) => out.push_str(v),
                Some(Err(e)) => {
                    out.push('<');
                    out.push_str(e);
                    out.push('>');
                }
                None => {}
            },
        }
    }
    out.push('\n');
    out
}

/// One breakpoint the client keeps the rest of.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Rule {
    /// Its line (0-based), as asked, then as the adapter bound it.
    pub line: usize,
    pub id: Option<i64>,
    /// The hit condition as written, and as read (`None`: not understood).
    pub hit: Option<(String, Option<HitCondition>)>,
    pub log: Option<String>,
    /// Its stops so far in this session.
    pub hits: u64,
    /// The console was told the hit condition is not understood.
    pub said: bool,
}

/// What a stop at a kept breakpoint comes to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Verdict {
    /// The owner sees the stop.
    Stop,
    /// The thread goes on, unseen.
    Go,
    /// The message is printed, then the thread goes on.
    Log(Vec<Part>),
    /// The hit condition is not understood: said once, then a stop.
    NotUnderstood(String),
}

impl Rule {
    /// One more stop here.
    pub fn hit(&mut self) -> Verdict {
        self.hits += 1;
        if let Some((text, condition)) = &self.hit {
            match condition {
                Some(c) if !c.met(self.hits) => return Verdict::Go,
                Some(_) => {}
                None if !self.said => {
                    self.said = true;
                    return Verdict::NotUnderstood(text.clone());
                }
                None => {}
            }
        }
        match &self.log {
            Some(message) => Verdict::Log(log_parts(message)),
            None => Verdict::Stop,
        }
    }
}

/// The breakpoints of each file the client keeps the rest of, as last
/// sent.
#[derive(Default)]
pub(crate) struct Emulation {
    files: HashMap<PathBuf, Vec<Rule>>,
    /// The lines of each file's lists sent and not yet answered, in order.
    asked: HashMap<PathBuf, std::collections::VecDeque<Vec<usize>>>,
}

impl Emulation {
    /// A `setBreakpoints`'s `arguments` for `path`, as they are written:
    /// each row's `logMessage` (without `log`, the adapter's log points)
    /// and `hitCondition` (without `hit`) taken out and kept. A row that
    /// kept its line and what was taken keeps its count.
    pub fn take(&mut self, path: &Path, arguments: &mut Value, log: bool, hit: bool) {
        let old = self.files.remove(path).unwrap_or_default();
        let mut rules = Vec::new();
        let Some(rows) = arguments
            .get_mut("breakpoints")
            .and_then(Value::as_array_mut)
        else {
            return;
        };
        let lines: Vec<usize> = rows
            .iter()
            .map(|r| {
                r.get("line")
                    .and_then(Value::as_i64)
                    .map_or(0, crate::protocol::from_protocol)
            })
            .collect();
        self.asked
            .entry(path.to_path_buf())
            .or_default()
            .push_back(lines);
        for row in rows {
            let Some(object) = row.as_object_mut() else {
                continue;
            };
            let message = if log {
                None
            } else {
                object
                    .remove("logMessage")
                    .and_then(|m| m.as_str().map(str::to_string))
                    .filter(|m| !m.is_empty())
            };
            let condition = if hit {
                None
            } else {
                object
                    .remove("hitCondition")
                    .and_then(|h| h.as_str().map(str::to_string))
                    .filter(|h| !h.trim().is_empty())
            };
            if message.is_none() && condition.is_none() {
                continue;
            }
            let line = object
                .get("line")
                .and_then(Value::as_i64)
                .map(crate::protocol::from_protocol)
                .unwrap_or(0);
            let hit = condition.map(|text| {
                let read = HitCondition::parse(&text);
                (text, read)
            });
            let hits = old
                .iter()
                .find(|r| r.line == line && r.hit == hit && r.log == message)
                .map_or(0, |r| r.hits);
            rules.push(Rule {
                line,
                id: None,
                hit,
                log: message,
                hits,
                said: false,
            });
        }
        if !rules.is_empty() {
            self.files.insert(path.to_path_buf(), rules);
        }
    }

    /// The adapter's answer to a file's `setBreakpoints` (its lists are
    /// answered in the order sent): each row's id and bound line.
    pub fn answered(&mut self, path: &Path, breakpoints: &[Breakpoint]) {
        let Some(asked) = self.asked.get_mut(path).and_then(|q| q.pop_front()) else {
            return;
        };
        let Some(rules) = self.files.get_mut(path) else {
            return;
        };
        for (line, b) in asked.iter().zip(breakpoints) {
            if let Some(rule) = rules.iter_mut().find(|r| r.line == *line && r.id.is_none()) {
                rule.id = b.id;
                if let Some(bound) = b.line {
                    rule.line = bound;
                }
            }
        }
    }

    /// A breakpoint the adapter moved by itself (bound later on another line).
    pub fn changed(&mut self, breakpoint: &Breakpoint) {
        let (Some(id), Some(line)) = (breakpoint.id, breakpoint.line) else {
            return;
        };
        for rule in self.files.values_mut().flatten() {
            if rule.id == Some(id) {
                rule.line = line;
            }
        }
    }

    pub fn is_empty(&self) -> bool {
        self.files.is_empty()
    }

    /// The rule a stop's `hitBreakpointIds` names.
    pub fn by_id(&mut self, ids: &[i64]) -> Option<&mut Rule> {
        self.files
            .values_mut()
            .flatten()
            .find(|r| r.id.is_some_and(|id| ids.contains(&id)))
    }

    /// The rule at a stopped frame's place (0-based line), the path as the
    /// adapter gives it or as the file system resolves both.
    pub fn at(&mut self, path: &Path, line: usize) -> Option<&mut Rule> {
        let key = if self.files.contains_key(path) {
            Some(path.to_path_buf())
        } else {
            let real = path.canonicalize().ok();
            self.files
                .keys()
                .find(|k| real.is_some() && k.canonicalize().ok() == real)
                .cloned()
        }?;
        self.files
            .get_mut(&key)?
            .iter_mut()
            .find(|r| r.line == line)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn hit_conditions_are_read_as_written() {
        use HitCondition::*;
        assert_eq!(HitCondition::parse("3"), Some(AtLeast(3)));
        assert_eq!(HitCondition::parse(" >= 3 "), Some(AtLeast(3)));
        assert_eq!(HitCondition::parse("==2"), Some(Equal(2)));
        assert_eq!(HitCondition::parse("= 2"), Some(Equal(2)));
        assert_eq!(HitCondition::parse("> 2"), Some(Greater(2)));
        assert_eq!(HitCondition::parse("<2"), Some(Less(2)));
        assert_eq!(HitCondition::parse("<= 2"), Some(LessOrEqual(2)));
        assert_eq!(HitCondition::parse("% 3"), Some(Every(3)));
        for bad in ["", "x", "%0", "> -1", "3 times", "2.5"] {
            assert_eq!(HitCondition::parse(bad), None, "{bad}");
        }
        let stops = |c: HitCondition| -> Vec<u64> { (1..=7).filter(|h| c.met(*h)).collect() };
        assert_eq!(stops(AtLeast(3)), [3, 4, 5, 6, 7]);
        assert_eq!(stops(Equal(3)), [3]);
        assert_eq!(stops(Greater(5)), [6, 7]);
        assert_eq!(stops(Less(3)), [1, 2]);
        assert_eq!(stops(LessOrEqual(2)), [1, 2]);
        assert_eq!(stops(Every(3)), [3, 6]);
    }

    #[test]
    fn a_log_message_is_text_and_expressions() {
        use Part::*;
        assert_eq!(
            log_parts("i = {i}, sum {a + b}!"),
            [
                Text("i = ".into()),
                Expression("i".into()),
                Text(", sum ".into()),
                Expression("a + b".into()),
                Text("!".into())
            ]
        );
        // Braces inside an expression, an unclosed one, an empty pair.
        assert_eq!(
            log_parts("{new[] {1}.Length} {x"),
            [Expression("new[] {1}.Length".into()), Text(" {x".into())]
        );
        assert_eq!(log_parts("{} and { }"), [Text("{} and { }".into())]);
        let parts = log_parts("i = {i} of {n}");
        assert_eq!(expressions(&parts), ["i", "n"]);
        assert_eq!(
            log_line(&parts, &[Ok("2".into()), Err("n is not defined".into())]),
            "i = 2 of <n is not defined>\n"
        );
        assert_eq!(log_line(&log_parts("plain"), &[]), "plain\n");
    }

    fn arguments() -> Value {
        json!({"source": {"path": "/w/a.cs"}, "breakpoints": [
            {"line": 11},
            {"line": 12, "logMessage": "i = {i}"},
            {"line": 14, "hitCondition": "2", "condition": "i > 0"},
        ]})
    }

    #[test]
    fn what_the_adapter_lacks_is_taken_out_and_kept() {
        let path = Path::new("/w/a.cs");
        let mut e = Emulation::default();
        let mut args = arguments();
        e.take(path, &mut args, false, false);
        assert_eq!(
            args["breakpoints"],
            json!([{"line": 11}, {"line": 12}, {"line": 14, "condition": "i > 0"}])
        );
        assert!(!e.is_empty());
        let bp = |id, line| Breakpoint {
            id: Some(id),
            verified: true,
            line: Some(line),
            message: None,
        };
        // The answer names the ids; the log point bound a line further.
        e.answered(path, &[bp(1, 10), bp(2, 12), bp(3, 13)]);
        assert!(e.at(path, 11).is_none());
        let log = e.at(path, 12).unwrap();
        assert_eq!(log.id, Some(2));
        assert_eq!(log.hit(), Verdict::Log(log_parts("i = {i}")));
        // The hit count: the second stop is the first seen.
        let counted = e.by_id(&[3]).unwrap();
        assert_eq!(counted.hit(), Verdict::Go);
        assert_eq!(counted.hit(), Verdict::Stop);
        assert_eq!(counted.hit(), Verdict::Stop);
        // Sent again unchanged, it keeps its count; moved, it starts again.
        let mut again = arguments();
        e.take(path, &mut again, false, false);
        assert_eq!(e.at(path, 13).unwrap().hits, 3);
        e.answered(path, &[bp(1, 10), bp(2, 12), bp(3, 13)]);
        // Bound later on another line by the adapter itself.
        e.changed(&bp(2, 20));
        assert!(e.at(path, 12).is_none());
        assert!(e.at(path, 20).unwrap().log.is_some());
        // An adapter that has both keeps both, and nothing is kept.
        let mut e = Emulation::default();
        let mut args = arguments();
        e.take(path, &mut args, true, true);
        assert_eq!(args, arguments());
        assert!(e.is_empty());
    }

    #[test]
    fn a_hit_condition_not_understood_is_said_once_then_stops() {
        let mut rule = Rule {
            line: 0,
            id: None,
            hit: Some(("twice".into(), None)),
            log: None,
            hits: 0,
            said: false,
        };
        assert_eq!(rule.hit(), Verdict::NotUnderstood("twice".into()));
        assert_eq!(rule.hit(), Verdict::Stop);
    }
}
