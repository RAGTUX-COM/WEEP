//! What the programs in a terminal say about themselves (M13): the Program
//! Status Protocol, OSC 7501, an open draft (revision 0.4,
//! <https://www.superlogical.com/rex/docs/build/program-status.md>), with
//! OSC 9;4's progress as the root record of a program that speaks only that.
//!
//! `vte` drops both, so a [`Scanner`] reads the PTY's bytes before it does
//! (`tee.rs`) and hands out what it [`Heard`]; [`Statuses`] keeps the
//! records. Everything in a report is untrusted text of a program that
//! already draws on the screen: a report that breaks a rule or a limit is
//! dropped whole, and nothing of one is ever written back.

use base64::alphabet::STANDARD;
use base64::engine::general_purpose::{GeneralPurpose, GeneralPurposeConfig};
use base64::engine::DecodePaddingMode;
use base64::Engine;

/// The whole sequence, `ESC ]` through its end.
const MAX_SEQUENCE: usize = 4096;
const MAX_KEY: usize = 16;
const MAX_MSG: usize = 2048;
const MAX_TITLE: usize = 192;
const MAX_WORD: usize = 32;
const MAX_ID: usize = 128;
const MAX_LEVELS: usize = 8;
const MAX_RECORDS: usize = 256;

/// The answer to `OSC 7501 ; ?`.
pub const ANSWER: &str =
    "\x1b]7501;?:states=idle,working,done,blocked,error:kinds=permission,question,auth\x1b\\";

/// What a program is doing, the least pressing first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum State {
    Idle,
    Done,
    Working,
    Error,
    Blocked,
}

/// What a blocked program waits for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Permission,
    Question,
    Auth,
}

/// One report, as the program sent it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Record {
    pub state: State,
    pub kind: Option<Kind>,
    /// Percent, while working or blocked.
    pub progress: Option<u8>,
    pub app: Option<String>,
    pub title: Option<String>,
    pub msg: Option<String>,
}

impl Record {
    fn new(state: State) -> Record {
        Record {
            state,
            kind: None,
            progress: None,
            app: None,
            title: None,
            msg: None,
        }
    }
}

/// What a scanner finds in the PTY's bytes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Heard {
    /// The program asks whether the terminal speaks the protocol.
    Query,
    /// A report on the record `id` (empty: the root).
    Report { id: String, record: Record },
    /// The record `id` goes, with those beneath it (empty: every one).
    Clear { id: String },
    /// OSC 9;4: the root record, unless the program speaks 7501.
    Progress(Option<Record>),
    /// The shell's prompt (OSC 133 `A`), from a shell that marks it.
    Prompt,
    /// A full reset (RIS).
    Reset,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Place {
    #[default]
    Ground,
    /// After an ESC.
    Escape,
    /// In an OSC whose text is kept.
    Osc,
    /// In a string that is not read: a DCS, SOS, PM or APC, or an OSC that
    /// is another's or too long. `true`: a BEL ends it (an OSC).
    Skipped(bool),
    /// After an ESC in an OSC that is kept: `\` ends it.
    OscEscape,
}

/// Finds the sequences in the PTY's bytes, wherever a read cut them.
#[derive(Debug, Default)]
pub struct Scanner {
    place: Place,
    text: Vec<u8>,
}

impl Scanner {
    /// Reads the next bytes; what they complete goes to `heard`, in order.
    pub fn read(&mut self, bytes: &[u8], mut heard: impl FnMut(Heard)) {
        self.step(bytes, &mut heard);
    }

    fn step(&mut self, bytes: &[u8], heard: &mut dyn FnMut(Heard)) {
        let mut rest = bytes;
        while !rest.is_empty() {
            // Nearly all of the output is no sequence: only an ESC matters.
            if self.place == Place::Ground {
                match rest.iter().position(|b| *b == 0x1b) {
                    Some(at) => rest = &rest[at + 1..],
                    None => return,
                }
                self.place = Place::Escape;
                continue;
            }
            // Nor does a string that is not read: only what ends it. (Output
            // full of links and titles, OSC 8 and 0, is mostly such strings.)
            if let Place::Skipped(osc) = self.place {
                let ends = |b: &u8| matches!(*b, 0x1b | 0x18 | 0x1a) || (osc && *b == 0x07);
                match rest.iter().position(ends) {
                    Some(at) => rest = &rest[at..],
                    None => return,
                }
            }
            let byte = rest[0];
            rest = &rest[1..];
            self.place = match (self.place, byte) {
                (Place::Escape, b']') => {
                    self.text.clear();
                    Place::Osc
                }
                (Place::Escape, b'P' | b'X' | b'^' | b'_') => Place::Skipped(false),
                (Place::Escape, b'c') => {
                    heard(Heard::Reset);
                    Place::Ground
                }
                (Place::OscEscape, b'\\') => {
                    self.end(2, heard);
                    Place::Ground
                }
                // An ESC ends any string; what follows it is a new sequence.
                (Place::Escape | Place::Skipped(_), 0x1b) => Place::Escape,
                (Place::OscEscape, _) => {
                    // The string ended without its end: no report. The byte
                    // belongs to the sequence the ESC began.
                    self.place = Place::Escape;
                    self.step(&[byte], heard);
                    self.place
                }
                (Place::Osc, 0x07) => {
                    self.end(1, heard);
                    Place::Ground
                }
                (Place::Osc, 0x1b) => Place::OscEscape,
                // CAN and SUB call a sequence off.
                (Place::Osc | Place::Skipped(_), 0x18 | 0x1a) => Place::Ground,
                (Place::Skipped(true), 0x07) => Place::Ground,
                (Place::Skipped(osc), _) => Place::Skipped(osc),
                (Place::Osc, byte) => {
                    self.text.push(byte);
                    if self.wanted() {
                        Place::Osc
                    } else {
                        Place::Skipped(true)
                    }
                }
                (Place::Escape | Place::Ground, _) => Place::Ground,
            };
        }
    }

    /// Whether the text so far can be a sequence read here.
    fn wanted(&self) -> bool {
        let text = self.text.as_slice();
        text.len() + 3 <= MAX_SEQUENCE
            && [&b"7501;"[..], b"9;4;", b"133;A"]
                .iter()
                .any(|p| text.starts_with(p) || p.starts_with(text))
    }

    fn end(&mut self, terminator: usize, heard: &mut dyn FnMut(Heard)) {
        if self.text.len() + 2 + terminator > MAX_SEQUENCE {
            return;
        }
        let Ok(text) = std::str::from_utf8(&self.text) else {
            return;
        };
        let found = if let Some(body) = text.strip_prefix("7501;") {
            report(body)
        } else if let Some(body) = text.strip_prefix("9;4;") {
            progress(body)
        } else {
            let mark = text.strip_prefix("133;A");
            mark.filter(|rest| rest.is_empty() || rest.starts_with(';'))
                .map(|_| Heard::Prompt)
        };
        if let Some(found) = found {
            heard(found);
        }
    }
}

/// The body of an OSC 7501; none when the report is ignored.
fn report(body: &str) -> Option<Heard> {
    if body.trim() == "?" {
        return Some(Heard::Query);
    }
    let (mut state, mut id, mut kind, mut percent) = (None, None, None, None);
    let (mut app, mut title, mut msg) = (None, None, None);
    for pair in body.split(':') {
        // A malformed pair is skipped, the rest still read.
        let Some((key, value)) = pair.split_once('=') else {
            continue;
        };
        let (key, value) = (key.trim(), value.trim());
        if key.len() > MAX_KEY {
            return None;
        }
        let word = |b: u8| b.is_ascii_alphanumeric() || b"_.,+/=-".contains(&b);
        if key.is_empty()
            || !key.bytes().all(|b| b.is_ascii_lowercase())
            || !value.bytes().all(word)
        {
            continue;
        }
        let slot = match key {
            "state" => &mut state,
            "id" => &mut id,
            "kind" => &mut kind,
            "progress" => &mut percent,
            "app" => &mut app,
            "title" => &mut title,
            "msg" => &mut msg,
            _ => continue,
        };
        *slot = Some(value);
    }
    // Checked before anything is used: one bad text drops the report.
    let title = title.map(|t| text(t, MAX_TITLE)).transpose().ok()?;
    let msg = msg.map(|t| text(t, MAX_MSG)).transpose().ok()?;
    let id = match id {
        Some(id) if is_id(id) => id.to_string(),
        Some(_) => return None,
        None => String::new(),
    };
    let state = match state? {
        "idle" => State::Idle,
        "working" => State::Working,
        "done" => State::Done,
        "blocked" => State::Blocked,
        "error" => State::Error,
        "clear" => return Some(Heard::Clear { id }),
        _ => return None,
    };
    let kind = match kind {
        Some("permission") => Some(Kind::Permission),
        Some("question") => Some(Kind::Question),
        Some("auth") => Some(Kind::Auth),
        _ => None,
    };
    let record = Record {
        state,
        kind: kind.filter(|_| state == State::Blocked),
        progress: percent
            .filter(|_| matches!(state, State::Working | State::Blocked))
            .filter(|p| p.bytes().all(|b| b.is_ascii_digit()))
            .and_then(|p| p.parse().ok())
            .filter(|p| *p <= 100),
        app: app.filter(|a| is_word(a)).map(str::to_string),
        title: title.filter(|t| !t.is_empty()),
        msg: msg.filter(|m| !m.is_empty()),
    };
    Some(Heard::Report { id, record })
}

/// ConEmu's progress, `st ; pr`: 0 none, 1 a percentage, 2 an error, 3 busy,
/// 4 paused.
fn progress(body: &str) -> Option<Heard> {
    let (state, percent) = body.split_once(';').unwrap_or((body, ""));
    let percent = percent.parse::<u8>().ok().filter(|p| *p <= 100);
    let working = |progress| {
        Some(Record {
            progress,
            ..Record::new(State::Working)
        })
    };
    Some(Heard::Progress(match state {
        "0" => None,
        "1" | "4" => working(percent),
        "2" => Some(Record::new(State::Error)),
        "3" => working(None),
        _ => return None,
    }))
}

/// Base64 of one line of UTF-8 text, at most `max` bytes decoded.
fn text(value: &str, max: usize) -> Result<String, ()> {
    if value.len() > max.div_ceil(3) * 4 {
        return Err(());
    }
    let config =
        GeneralPurposeConfig::new().with_decode_padding_mode(DecodePaddingMode::Indifferent);
    let bytes = GeneralPurpose::new(&STANDARD, config)
        .decode(value)
        .map_err(|_| ())?;
    let text = String::from_utf8(bytes).map_err(|_| ())?;
    if text.len() > max || text.chars().any(char::is_control) {
        return Err(());
    }
    Ok(text)
}

fn is_word(word: &str) -> bool {
    (1..=MAX_WORD).contains(&word.len())
        && word
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_.+-".contains(&b))
}

fn is_id(id: &str) -> bool {
    id.len() <= MAX_ID && id.split('/').count() <= MAX_LEVELS && id.split('/').all(is_word)
}

/// `text` as it may be shown outside the grid: without the characters that
/// turn its direction or are not seen.
pub fn plain(text: &str) -> String {
    let unseen = |c: char| {
        matches!(c,
            '\u{ad}' | '\u{34f}' | '\u{61c}' | '\u{115f}' | '\u{1160}' | '\u{17b4}' | '\u{17b5}'
            | '\u{180b}'..='\u{180f}' | '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}'
            | '\u{2060}'..='\u{206f}' | '\u{3164}' | '\u{feff}' | '\u{ffa0}'
            | '\u{fff0}'..='\u{fffb}' | '\u{e0000}'..='\u{e0fff}')
    };
    text.chars()
        .filter(|c| !c.is_control() && !unseen(*c))
        .collect::<String>()
        .trim()
        .to_string()
}

#[derive(Clone, Debug)]
struct Kept {
    id: String,
    record: Record,
    /// The process group in the foreground when it was reported.
    owner: Option<u32>,
    /// Counts the reports: the oldest makes room, the newest shows.
    at: u64,
}

impl Kept {
    /// Whether it is only true while its program runs: no result.
    fn lives(&self) -> bool {
        matches!(
            self.record.state,
            State::Working | State::Blocked | State::Idle
        )
    }
}

/// The records of one terminal.
#[derive(Clone, Debug, Default)]
pub struct Statuses {
    kept: Vec<Kept>,
    /// The program speaks 7501: its OSC 9;4 is no longer read, until a reset.
    speaks: bool,
    count: u64,
}

impl Statuses {
    /// Takes in what was heard while `owner` was in the foreground. Whether
    /// anything changed.
    pub fn hear(&mut self, heard: Heard, owner: Option<u32>) -> bool {
        match heard {
            Heard::Query => false,
            Heard::Report { id, record } => {
                if !self.speaks {
                    self.speaks = true;
                    self.kept.clear();
                }
                self.keep(id, record, owner);
                true
            }
            Heard::Clear { id } => {
                self.speaks = true;
                let before = self.kept.len();
                self.kept.retain(|k| {
                    let beneath = k.id.strip_prefix(&id).is_some_and(|r| r.starts_with('/'));
                    !(id.is_empty() || k.id == id || beneath)
                });
                self.kept.len() != before
            }
            Heard::Progress(_) if self.speaks => false,
            Heard::Progress(Some(record)) => {
                let same = self.kept.first().is_some_and(|k| k.record == record);
                self.keep(String::new(), record, owner);
                !same
            }
            Heard::Progress(None) => {
                let some = !self.kept.is_empty();
                self.kept.clear();
                some
            }
            Heard::Prompt => self.end(|_| true),
            Heard::Reset => {
                let some = !self.kept.is_empty();
                self.speaks = false;
                self.kept.clear();
                some
            }
        }
    }

    fn keep(&mut self, id: String, record: Record, owner: Option<u32>) {
        self.count += 1;
        self.kept.retain(|k| k.id != id);
        if self.kept.len() >= MAX_RECORDS {
            if let Some(oldest) = (0..self.kept.len()).min_by_key(|ix| self.kept[*ix].at) {
                self.kept.remove(oldest);
            }
        }
        self.kept.push(Kept {
            id,
            record,
            owner,
            at: self.count,
        });
    }

    /// Drops what is only true while its program runs, of the owners `gone`.
    fn end(&mut self, gone: impl Fn(Option<u32>) -> bool) -> bool {
        let before = self.kept.len();
        self.kept.retain(|k| !(k.lives() && gone(k.owner)));
        self.kept.len() != before
    }

    /// The programs that ended take their records with them, but for a
    /// result (`done`, `error`), which waits to be seen.
    pub fn owners_gone(&mut self, gone: impl Fn(u32) -> bool) -> bool {
        self.end(|owner| owner.is_some_and(&gone))
    }

    /// The terminal's process ended.
    pub fn exited(&mut self) -> bool {
        self.end(|_| true)
    }

    /// Whether a record is there that its program's end would drop.
    pub fn live(&self) -> bool {
        self.kept.iter().any(Kept::lives)
    }

    /// Whether the terminal's program would be missed. What it says of
    /// itself counts first; one that says nothing is busy while something
    /// other than the shell is in the foreground (`foreground`). `idle` is
    /// the word of the process group that said it, and only while that one
    /// is in the foreground (`group`): it says nothing of a program started
    /// after it, nor, where the system tells no group (Windows), of any.
    pub fn busy(&self, group: Option<u32>, foreground: bool) -> bool {
        match self.top().map(|r| r.state) {
            Some(State::Idle) => foreground && !self.idle_in(group),
            Some(_) => true,
            None => foreground,
        }
    }

    fn idle_in(&self, group: Option<u32>) -> bool {
        let idle = |k: &Kept| k.record.state == State::Idle && k.owner == group;
        group.is_some() && self.kept.iter().any(idle)
    }

    /// The name of the program that closing would end, where it is one that
    /// reports: [`Statuses::app`], but for an `idle` left by another.
    pub fn running_app(&self, group: Option<u32>) -> Option<&str> {
        let left = self.top()?.state == State::Idle && !self.idle_in(group);
        self.app().filter(|_| !left)
    }

    /// The user came back and typed: the results have been seen.
    pub fn seen(&mut self) -> bool {
        let before = self.kept.len();
        self.kept
            .retain(|k| !matches!(k.record.state, State::Done | State::Error));
        self.kept.len() != before
    }

    /// The record that shows: the most pressing, of those the newest.
    pub fn top(&self) -> Option<&Record> {
        self.kept
            .iter()
            .max_by_key(|k| (k.record.state, k.at))
            .map(|k| &k.record)
    }

    /// The name of the program behind the record that shows, its own or its
    /// nearest ancestor's.
    pub fn app(&self) -> Option<&str> {
        let top = self.kept.iter().max_by_key(|k| (k.record.state, k.at))?;
        let mut id = top.id.as_str();
        loop {
            let kept = self.kept.iter().find(|k| k.id == id);
            if let Some(app) = kept.and_then(|k| k.record.app.as_deref()) {
                return Some(app);
            }
            if id.is_empty() {
                return None;
            }
            id = id.rsplit_once('/').map_or("", |(parent, _)| parent);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn b64(text: &str) -> String {
        base64::engine::general_purpose::STANDARD.encode(text)
    }

    fn scan(bytes: &[u8]) -> Vec<Heard> {
        let mut out = Vec::new();
        Scanner::default().read(bytes, |h| out.push(h));
        out
    }

    fn one(body: &str) -> Option<Record> {
        match scan(format!("\x1b]7501;{body}\x07").as_bytes()).pop() {
            Some(Heard::Report { record, .. }) => Some(record),
            _ => None,
        }
    }

    fn say(statuses: &mut Statuses, body: &str, owner: u32) {
        for heard in scan(format!("\x1b]7501;{body}\x1b\\").as_bytes()) {
            statuses.hear(heard, Some(owner));
        }
    }

    fn top(statuses: &Statuses) -> Option<State> {
        statuses.top().map(|r| r.state)
    }

    /// Every sequence read here among ones that are not, cut anywhere.
    #[test]
    fn a_cut_anywhere_hears_the_same() {
        let stream = format!(
            "ls\r\n\x1b[31mred\x1b[0m\x1b]0;title\x07\x1b]7501;?\x1b\\\x1b[c\
             \x1b]7501;state=blocked:kind=permission:app=claude-code:msg={}\x07\
             \x1bP7501;state=done\x1b\\\x1b]9;4;1;40\x07\x1b]133;A;k=i\x1b\\é\x1bc\
             \x1b]7501;state=clear:id=a/b\x1b\\",
            b64("trust this folder")
        );
        let whole = scan(stream.as_bytes());
        assert_eq!(whole.len(), 6, "{whole:?}");
        assert_eq!(whole[0], Heard::Query);
        let Heard::Report { id, record } = &whole[1] else {
            panic!("{whole:?}");
        };
        assert_eq!(id, "");
        assert_eq!(record.kind, Some(Kind::Permission));
        assert_eq!(record.msg.as_deref(), Some("trust this folder"));
        assert!(matches!(&whole[2], Heard::Progress(Some(r)) if r.progress == Some(40)));
        assert_eq!(whole[3..5], [Heard::Prompt, Heard::Reset]);
        for cut in 0..=stream.len() {
            let mut scanner = Scanner::default();
            let mut out = Vec::new();
            scanner.read(&stream.as_bytes()[..cut], |h| out.push(h));
            scanner.read(&stream.as_bytes()[cut..], |h| out.push(h));
            assert_eq!(out, whole, "cut at {cut}");
        }
        let mut scanner = Scanner::default();
        let mut out = Vec::new();
        for byte in stream.as_bytes() {
            scanner.read(&[*byte], |h| out.push(h));
        }
        assert_eq!(out, whole);
    }

    #[test]
    fn what_ends_or_calls_off_a_sequence() {
        let done = "\x1b]7501;state=done";
        assert_eq!(scan(format!("{done}\x07").as_bytes()).len(), 1);
        assert_eq!(scan(format!("{done}\x1b\\").as_bytes()).len(), 1);
        // Cut short by another sequence, or called off: no report.
        assert_eq!(scan(format!("{done}\x1b[m").as_bytes()), []);
        assert_eq!(scan(format!("{done}\x18\x07").as_bytes()), []);
        // The sequence that cut it is still read.
        assert_eq!(scan(format!("{done}{done}\x07").as_bytes()).len(), 1);
        assert_eq!(scan(format!("{done}\x1bc").as_bytes()), [Heard::Reset]);
        // Another OSC with these digits is not it.
        assert_eq!(scan(b"\x1b]75010;state=done\x07\x1b]133;B\x07"), []);
        assert_eq!(scan(b"\x1b]9;hello\x07\x1b]133;AB\x07"), []);
        // A string that is not read is passed over to its end; what
        // follows is read.
        let link = "\x1b]8;;file:///a\x07text";
        assert_eq!(scan(format!("{link}{done}\x07").as_bytes()).len(), 1);
        assert_eq!(
            scan(format!("\x1b_a long one\x18{done}\x07").as_bytes()).len(),
            1
        );
        assert_eq!(
            scan(format!("\x1b]8;;a\x1b\\{done}\x07").as_bytes()).len(),
            1
        );
    }

    #[test]
    fn a_reports_pairs() {
        let r = one("state=working:progress=40:app=brew:kind=auth").unwrap();
        assert_eq!((r.state, r.progress), (State::Working, Some(40)));
        // `kind` counts with `blocked` only.
        assert_eq!((r.app.as_deref(), r.kind), (Some("brew"), None));
        // Bad pairs and unknown keys are skipped, the last of a key counts.
        let r = one("state=idle:nonsense:=x:X=1:later=1: state = done :progress=5").unwrap();
        assert_eq!((r.state, r.progress), (State::Done, None));
        for bad in ["101", "-1", "+5", "x", "", "300"] {
            let r = one(&format!("state=working:progress={bad}")).unwrap();
            assert_eq!(r.progress, None, "{bad}");
        }
        assert_eq!(one("state=blocked:kind=other").unwrap().kind, None);
        // No state, or a later one: ignored.
        assert_eq!(one("app=brew"), None);
        assert_eq!(one("state=paused"), None);
        // Text without its padding.
        let r = one("state=done:msg=SGVhbHRoeQ").unwrap();
        assert_eq!(r.msg.as_deref(), Some("Healthy"));
    }

    #[test]
    fn a_report_that_breaks_a_rule_is_dropped_whole() {
        for body in [
            "state=done:msg=%%%%".to_string() + ":title=SGk=:msg=a",
            format!("state=done:msg={}", b64("two\nlines")),
            format!("state=done:title={}", b64("\u{85}")),
            format!("state=done:title={}", b64(&"x".repeat(193))),
            format!("state=done:msg={}", b64(&"x".repeat(2049))),
            "state=done:msg=/w==".into(),
            "state=done:id=a//b".into(),
            format!("state=done:id={}", "a".repeat(33)),
            "state=done:id=1/2/3/4/5/6/7/8/9".into(),
            format!("state=done:{}=1", "k".repeat(17)),
        ] {
            assert_eq!(one(&body), None, "{body}");
        }
        assert!(one(&format!("state=done:msg={}", b64(&"x".repeat(2048)))).is_some());
        assert!(one(&format!("state=done:title={}", b64(&"x".repeat(192)))).is_some());
        assert!(one("state=done:id=1/2/3/4/5/6/7/8").is_some());
        // 4096 bytes in all, with the seven of `ESC ]7501;` and the BEL.
        let body = |all: usize| format!("state=done:z={}", "x".repeat(all - 8 - 13));
        assert!(one(&body(4096)).is_some());
        assert_eq!(one(&body(4097)), None);
    }

    #[test]
    fn records_and_what_shows() {
        let mut s = Statuses::default();
        say(&mut s, "state=working:app=deploy", 7);
        say(&mut s, "state=blocked:id=eu/west", 7);
        say(&mut s, "state=done:id=us", 7);
        assert_eq!((top(&s), s.app()), (Some(State::Blocked), Some("deploy")));
        // A report replaces its record completely.
        say(&mut s, "state=working", 7);
        assert_eq!(s.app(), None);
        // `eu` takes `eu/west` with it, not `europe`.
        say(&mut s, "state=blocked:id=europe", 7);
        say(&mut s, "state=clear:id=eu", 7);
        assert_eq!(s.kept.len(), 3);
        say(&mut s, "state=clear", 7);
        assert_eq!(top(&s), None);
    }

    #[test]
    fn how_long_a_record_lives() {
        let all = |s: &mut Statuses| {
            for (id, state) in ["idle", "working", "blocked", "done", "error"]
                .iter()
                .enumerate()
            {
                say(s, &format!("state={state}:id={id}"), 7);
            }
        };
        let mut s = Statuses::default();
        all(&mut s);
        assert!(s.live());
        assert!(!s.owners_gone(|pid| pid == 8));
        assert!(s.owners_gone(|pid| pid == 7));
        assert_eq!((s.kept.len(), s.live()), (2, false));
        assert!(s.seen());
        assert_eq!(top(&s), None);
        all(&mut s);
        assert!(s.hear(Heard::Prompt, None));
        assert_eq!(top(&s), Some(State::Error));
        assert!(s.hear(Heard::Reset, None));
        assert_eq!(top(&s), None);
    }

    #[test]
    fn progress_until_the_protocol_is_spoken() {
        let mut s = Statuses::default();
        let hear = |s: &mut Statuses, body: &str| {
            let found = scan(format!("\x1b]9;4;{body}\x07").as_bytes());
            found.into_iter().any(|h| s.hear(h, Some(7)))
        };
        assert!(hear(&mut s, "1;40"));
        assert!(!hear(&mut s, "1;40"));
        assert_eq!(s.top().and_then(|r| r.progress), Some(40));
        assert!(hear(&mut s, "2"));
        assert_eq!(top(&s), Some(State::Error));
        assert!(hear(&mut s, "0"));
        assert_eq!(top(&s), None);
        say(&mut s, "state=blocked", 7);
        assert!(!hear(&mut s, "3"));
        assert_eq!(top(&s), Some(State::Blocked));
        s.hear(Heard::Reset, None);
        assert!(hear(&mut s, "3"));
    }

    #[test]
    fn at_most_256_records() {
        let mut s = Statuses::default();
        for id in 0..300 {
            say(&mut s, &format!("state=working:id=r{id}"), 7);
        }
        assert_eq!(s.kept.len(), MAX_RECORDS);
        assert!(s.kept.iter().all(|k| k.id != "r43"));
        assert!(s.kept.iter().any(|k| k.id == "r44"));
    }

    #[test]
    fn text_shown_outside_the_grid() {
        assert_eq!(plain("a\u{202e}b\u{200b}c\u{e0041}\u{feff} "), "abc");
        assert_eq!(plain("Zürich 日本 👍"), "Zürich 日本 👍");
    }

    #[test]
    fn who_would_be_missed() {
        let mut s = Statuses::default();
        // One that says nothing (`npm run dev`) is known by the foreground.
        assert!(s.busy(Some(7), true));
        assert!(!s.busy(Some(7), false));
        // Its own word counts first: an agent at its prompt is idle.
        say(&mut s, "state=idle:app=agent", 7);
        assert!(!s.busy(Some(7), true));
        assert_eq!(s.running_app(Some(7)), Some("agent"));
        // Its word says nothing of the program that runs after it.
        assert!(s.busy(Some(8), true));
        assert_eq!(s.running_app(Some(8)), None);
        assert!(!s.busy(Some(8), false));
        // Windows: nobody knows whose word it is, and a shell with a child
        // is busy.
        let mut s = Statuses::default();
        for idle in scan(b"\x1b]7501;state=idle:app=agent\x07") {
            s.hear(idle, None);
        }
        assert!(s.busy(None, true));
        assert_eq!(s.running_app(None), None);
        assert!(!s.busy(None, false));
        for state in ["working", "blocked", "done", "error"] {
            let mut s = Statuses::default();
            say(&mut s, &format!("state={state}"), 7);
            assert!(s.busy(Some(8), false), "{state}");
        }
    }

    /// Bytes of every kind: no panic, and memory stays bounded.
    #[test]
    fn noise() {
        let mut seed = 0x2545_f491_4f6c_dd1d_u64;
        let mut scanner = Scanner::default();
        let mut s = Statuses::default();
        let words: [&[u8]; 8] = [
            b"\x1b]7501;",
            b"state=done",
            b":id=a",
            b"\x1b\\",
            b"\x07",
            b"\x1b",
            b"\x9d",
            b":",
        ];
        for _ in 0..200_000 {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            let word = words[(seed % 8) as usize];
            let byte = [(seed >> 32) as u8];
            let bytes = if seed & 0x100 == 0 { word } else { &byte[..] };
            scanner.read(bytes, |h| {
                s.hear(h, Some(1));
            });
            assert!(scanner.text.len() <= MAX_SEQUENCE);
        }
        assert!(s.kept.len() <= MAX_RECORDS);
    }
}
