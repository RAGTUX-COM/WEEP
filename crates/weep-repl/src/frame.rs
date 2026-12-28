//! The console's protocol with its driver (WEEP's own, `docs/weep-ids.md`).
//!
//! **To the driver** (its standard input): a frame is `<kind> <length>\n`
//! then that many bytes of UTF-8. `x` runs the text, `l` answers an
//! `input()` with a line (without its newline), `t` asks what completes
//! the text (the field's, up to the caret; 2026-12-24).
//!
//! **From the driver** (its standard output): a frame is the mark
//! [`MARK`], then `<kind>:<length>\n`, then that many bytes. `r` says the
//! interpreter is ready (the text: its version line), `o` and `e` are what
//! the code wrote to `sys.stdout` and `sys.stderr`, `i` asks for a line
//! (the text: the prompt), `d` ends a run (`ok`, `error` or
//! `interrupted`), `c` answers a `t` (the text: the word that is
//! completed, then a line per name that completes it; the word alone when
//! nothing does). Anything between frames is the process's own bytes
//! (a C extension or a child process writing to the descriptor itself),
//! shown as output. The process's standard error is shown as error output
//! as it comes.

/// What starts a frame from the driver: a NUL and an ESC, which text a
/// program prints holds almost never, then a word.
pub const MARK: &[u8] = b"\x00\x1bWEEP:";

/// How a run ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Ok,
    /// An exception, its traceback written to `sys.stderr`; a syntax error.
    Error,
    /// Ctrl+C: `KeyboardInterrupt`.
    Interrupted,
}

impl Status {
    fn parse(word: &str) -> Status {
        match word {
            "ok" => Status::Ok,
            "interrupted" => Status::Interrupted,
            _ => Status::Error,
        }
    }
}

/// What the session tells its owner.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    /// The interpreter is up; its version line.
    Ready(String),
    /// Text the code wrote; `error` for its error stream.
    Output { text: String, error: bool },
    /// The code asks for a line (`input()`); the prompt.
    Input(String),
    /// A run ended.
    Done(Status),
    /// The process ended, with its exit code (none when a signal ended it).
    Exited(Option<i32>),
    /// What completes the text asked about ([`crate::complete`]): the
    /// `word` at its end and the names it may become, each whole (the
    /// word's own start included).
    Completions { word: String, items: Vec<String> },
}

/// A frame to the driver.
pub fn request(kind: char, text: &str) -> Vec<u8> {
    let mut out = format!("{kind} {}\n", text.len()).into_bytes();
    out.extend_from_slice(text.as_bytes());
    out
}

/// Reads the driver's standard output as it arrives, in pieces cut
/// anywhere: frames, and raw bytes between them as output.
#[derive(Debug, Default)]
pub struct Reader {
    buf: Vec<u8>,
}

impl Reader {
    /// The events of `bytes` together with what came before.
    pub fn feed(&mut self, bytes: &[u8]) -> Vec<Event> {
        self.buf.extend_from_slice(bytes);
        let mut events = Vec::new();
        loop {
            match find(&self.buf, MARK) {
                Some(0) => match self.frame() {
                    Some(event) => events.extend(event),
                    None => break,
                },
                Some(at) => {
                    let raw: Vec<u8> = self.buf.drain(..at).collect();
                    push_raw(&mut events, &raw);
                }
                None => {
                    // Keep what could still start a mark, and an unfinished
                    // UTF-8 character.
                    let keep = partial_mark(&self.buf).max(unfinished_utf8(&self.buf));
                    let cut = self.buf.len() - keep;
                    if cut == 0 {
                        break;
                    }
                    let raw: Vec<u8> = self.buf.drain(..cut).collect();
                    push_raw(&mut events, &raw);
                    break;
                }
            }
        }
        events
    }

    /// What is left at the end of the stream, as output.
    pub fn finish(&mut self) -> Vec<Event> {
        let raw = std::mem::take(&mut self.buf);
        let mut events = Vec::new();
        push_raw(&mut events, &raw);
        events
    }

    /// The frame at the start of the buffer, taken off it; `None` while it
    /// has not all arrived. A broken header is passed on as raw bytes.
    fn frame(&mut self) -> Option<Option<Event>> {
        let head_start = MARK.len();
        let newline = self.buf[head_start..].iter().position(|&b| b == b'\n')?;
        let head = String::from_utf8_lossy(&self.buf[head_start..head_start + newline]).to_string();
        let parsed = head
            .split_once(':')
            .and_then(|(kind, len)| Some((kind.to_string(), len.parse::<usize>().ok()?)));
        let Some((kind, len)) = parsed else {
            // Not a frame after all: the mark's bytes as output.
            let raw: Vec<u8> = self.buf.drain(..head_start).collect();
            let mut events = Vec::new();
            push_raw(&mut events, &raw);
            return Some(events.pop());
        };
        let body_start = head_start + newline + 1;
        if self.buf.len() < body_start + len {
            return None;
        }
        let body: Vec<u8> = self
            .buf
            .drain(..body_start + len)
            .skip(body_start)
            .collect();
        let text = String::from_utf8_lossy(&body).into_owned();
        Some(match kind.as_str() {
            "r" => Some(Event::Ready(text)),
            "o" => Some(Event::Output { text, error: false }),
            "e" => Some(Event::Output { text, error: true }),
            "i" => Some(Event::Input(text)),
            "d" => Some(Event::Done(Status::parse(&text))),
            "c" => {
                let mut lines = text.split('\n').map(str::to_string);
                let word = lines.next().unwrap_or_default();
                Some(Event::Completions {
                    word,
                    items: lines.filter(|l| !l.is_empty()).collect(),
                })
            }
            _ => None,
        })
    }
}

fn push_raw(events: &mut Vec<Event>, raw: &[u8]) {
    if raw.is_empty() {
        return;
    }
    let text = String::from_utf8_lossy(raw).into_owned();
    // Raw bytes after raw bytes, or after output: one piece.
    if let Some(Event::Output {
        text: last,
        error: false,
    }) = events.last_mut()
    {
        last.push_str(&text);
    } else {
        events.push(Event::Output { text, error: false });
    }
}

fn find(hay: &[u8], needle: &[u8]) -> Option<usize> {
    hay.windows(needle.len()).position(|w| w == needle)
}

/// How many bytes at the end of `buf` are the start of [`MARK`].
fn partial_mark(buf: &[u8]) -> usize {
    (1..MARK.len())
        .rev()
        .find(|&n| buf.len() >= n && buf[buf.len() - n..] == MARK[..n])
        .unwrap_or(0)
}

/// How many bytes at the end of `buf` are a UTF-8 character not yet whole.
fn unfinished_utf8(buf: &[u8]) -> usize {
    for back in 1..=3.min(buf.len()) {
        let b = buf[buf.len() - back];
        if b & 0xC0 == 0x80 {
            continue; // a continuation byte: look further back
        }
        let need = match b {
            b if b & 0xE0 == 0xC0 => 2,
            b if b & 0xF0 == 0xE0 => 3,
            b if b & 0xF8 == 0xF0 => 4,
            _ => return 0,
        };
        return if back < need { back } else { 0 };
    }
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    fn framed(kind: &str, text: &str) -> Vec<u8> {
        let mut out = MARK.to_vec();
        out.extend_from_slice(format!("{kind}:{}\n", text.len()).as_bytes());
        out.extend_from_slice(text.as_bytes());
        out
    }

    fn out(text: &str) -> Event {
        Event::Output {
            text: text.into(),
            error: false,
        }
    }

    #[test]
    fn frames_and_raw_bytes_between_them() {
        let mut bytes = framed("r", "Python 3.13");
        bytes.extend_from_slice(b"raw\n");
        bytes.extend(framed("o", "3\n"));
        bytes.extend(framed("e", "Traceback\n"));
        bytes.extend(framed("i", "name? "));
        bytes.extend(framed("d", "error"));
        bytes.extend(framed("c", "os.pa\nos.pardir\nos.path"));
        bytes.extend(framed("c", "zz"));
        let events = Reader::default().feed(&bytes);
        assert_eq!(
            events,
            vec![
                Event::Ready("Python 3.13".into()),
                out("raw\n"),
                out("3\n"),
                Event::Output {
                    text: "Traceback\n".into(),
                    error: true
                },
                Event::Input("name? ".into()),
                Event::Done(Status::Error),
                Event::Completions {
                    word: "os.pa".into(),
                    items: vec!["os.pardir".into(), "os.path".into()],
                },
                Event::Completions {
                    word: "zz".into(),
                    items: Vec::new(),
                },
            ]
        );
    }

    /// The same events whatever the pieces the pipe gives, a mark, a
    /// header and a character split included.
    #[test]
    fn a_stream_cut_anywhere_reads_the_same() {
        let mut bytes = b"before \xc3\xa9 ".to_vec();
        bytes.extend(framed("o", "caf\u{e9} \u{1f972}\n"));
        bytes.extend_from_slice("tail \u{1f972}".as_bytes());
        bytes.extend(framed("d", "ok"));
        // Output may come in more pieces: neighbours joined to compare.
        let joined = |events: Vec<Event>| {
            let mut joined: Vec<Event> = Vec::new();
            for e in events {
                match (joined.last_mut(), e) {
                    (
                        Some(Event::Output { text, error: false }),
                        Event::Output {
                            text: t,
                            error: false,
                        },
                    ) => text.push_str(&t),
                    (_, e) => joined.push(e),
                }
            }
            joined
        };
        let whole = {
            let mut r = Reader::default();
            let mut e = r.feed(&bytes);
            e.extend(r.finish());
            joined(e)
        };
        for size in 1..bytes.len() {
            let mut r = Reader::default();
            let mut events = Vec::new();
            for piece in bytes.chunks(size) {
                events.extend(r.feed(piece));
            }
            events.extend(r.finish());
            assert_eq!(joined(events), whole, "pieces of {size}");
        }
        assert_eq!(
            whole,
            vec![
                out("before \u{e9} caf\u{e9} \u{1f972}\ntail \u{1f972}"),
                Event::Done(Status::Ok)
            ]
        );
    }

    #[test]
    fn a_broken_header_is_output() {
        let mut bytes = MARK.to_vec();
        bytes.extend_from_slice(b"zz\nrest");
        let mut r = Reader::default();
        let mut events = r.feed(&bytes);
        events.extend(r.finish());
        let text: String = events
            .iter()
            .map(|e| match e {
                Event::Output { text, .. } => text.as_str(),
                _ => "",
            })
            .collect();
        assert!(text.ends_with("zz\nrest"), "{text:?}");
    }

    #[test]
    fn a_request_is_its_length_then_its_bytes() {
        assert_eq!(
            request('x', "print('é')"),
            b"x 11\nprint('\xc3\xa9')".to_vec()
        );
    }
}
