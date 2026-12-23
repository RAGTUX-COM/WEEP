//! A REPL run as it is, with no driver of WEEP's inside it (F# Interactive,
//! `dotnet fsi`): what is sent is the REPL's own input, and WEEP learns
//! that an entry ended from a sentinel it sends after each one, a line of
//! the REPL's language that prints [`crate::frame`]'s done frame on both
//! the standard output and the standard error. The entry ended when both
//! streams have shown it: what the entry wrote on either came before.
//!
//! - [`Sentinel`]: what a language gives: the line run once at the start
//!   (it prints the ready frame with the version), how an entry is written
//!   with its sentinel, the REPL's prompt, and how a run ended, read from
//!   what it wrote to the error stream.
//! - [`PromptFilter`]: the REPL's prompt taken out of its standard output
//!   where it stands next to a frame (before the sentinel's, after one).
//! - [`Merge`]: the two streams' events as one, a done frame let through
//!   once both streams have shown it, with its status.

use crate::frame::{Event, Status};

/// What a REPL with no driver gives its console.
pub struct Sentinel {
    /// Sent once the process is up: prints the ready frame (the version
    /// line) on the standard output.
    pub prelude: &'static str,
    /// An entry as the REPL reads it, followed by the sentinel.
    pub entry: fn(&str) -> String,
    /// The REPL's prompt, which it prints before it reads an entry.
    pub prompt: &'static str,
    /// How a run ended, from what it wrote to the error stream.
    pub status: fn(&str) -> Status,
}

impl std::fmt::Debug for Sentinel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Sentinel")
            .field("prompt", &self.prompt)
            .finish_non_exhaustive()
    }
}

/// The REPL's prompt taken out of its standard output where it stands next
/// to a frame: at the end of the text before one (the prompt the REPL
/// printed before it read the sentinel, with the blank line before it),
/// and at the start of the text after one (the prompt for the next entry).
/// A prompt inside the text (an entry of several of the REPL's own
/// entries) stays.
#[derive(Debug)]
pub struct PromptFilter {
    prompt: &'static str,
    /// Text not passed on yet: it may end in the prompt.
    held: String,
    /// The last thing passed on was a frame (or nothing yet): a prompt
    /// at the start of the next text goes.
    after_frame: bool,
}

impl PromptFilter {
    pub fn new(prompt: &'static str) -> PromptFilter {
        PromptFilter {
            prompt,
            held: String::new(),
            after_frame: true,
        }
    }

    /// The events of `events` with the prompt taken out.
    pub fn feed(&mut self, events: Vec<Event>) -> Vec<Event> {
        let mut out = Vec::new();
        for event in events {
            match event {
                Event::Output { text, error: false } => {
                    self.held.push_str(&text);
                    self.release(&mut out, false);
                }
                frame => {
                    self.release(&mut out, true);
                    out.push(frame);
                    self.after_frame = true;
                }
            }
        }
        out
    }

    /// What is held, at the stream's end.
    pub fn finish(&mut self) -> Vec<Event> {
        let mut out = Vec::new();
        self.after_frame = false;
        let text = std::mem::take(&mut self.held);
        push(&mut out, text);
        out
    }

    /// The prompt's two forms: after a blank line, and alone.
    fn patterns(&self) -> [String; 2] {
        [format!("\n{}", self.prompt), self.prompt.to_string()]
    }

    fn release(&mut self, out: &mut Vec<Event>, before_frame: bool) {
        let patterns = self.patterns();
        if self.after_frame {
            // Wait while the text could still become the prompt.
            if !before_frame
                && patterns
                    .iter()
                    .any(|p| p.len() > self.held.len() && p.starts_with(self.held.as_str()))
            {
                return;
            }
            if let Some(p) = patterns.iter().find(|p| self.held.starts_with(p.as_str())) {
                self.held.drain(..p.len());
            }
            self.after_frame = false;
        }
        if before_frame {
            if let Some(p) = patterns.iter().find(|p| self.held.ends_with(p.as_str())) {
                let keep = self.held.len() - p.len();
                self.held.truncate(keep);
            }
            let text = std::mem::take(&mut self.held);
            push(out, text);
            return;
        }
        // Hold back an end that could be the start of the prompt.
        let hold = patterns
            .iter()
            .flat_map(|p| {
                (1..=p.len())
                    .filter(|&n| p.is_char_boundary(n) && self.held.ends_with(&p[..n]))
                    .max()
            })
            .max()
            .unwrap_or(0);
        let cut = self.held.len() - hold;
        let text: String = self.held.drain(..cut).collect();
        push(out, text);
    }
}

fn push(out: &mut Vec<Event>, text: String) {
    if !text.is_empty() {
        out.push(Event::Output { text, error: false });
    }
}

/// A stream's bytes with each CRLF made LF, a CR at a piece's end held
/// until the next shows what follows it. F# Interactive on Windows ends
/// its own lines with CRLF (`val x: int = 3\r\n`, seen with SDK 11.0.101
/// on Windows 11), the sentinel's with LF: the prompt filter and the
/// console see LF only, as on Linux.
#[derive(Debug, Default)]
pub struct Crlf {
    held_cr: bool,
}

impl Crlf {
    /// The piece `bytes` as passed on.
    pub fn feed(&mut self, bytes: &[u8]) -> Vec<u8> {
        let mut out = Vec::with_capacity(bytes.len() + 1);
        if std::mem::take(&mut self.held_cr) && bytes.first() != Some(&b'\n') {
            out.push(b'\r');
        }
        let mut i = 0;
        while i < bytes.len() {
            let b = bytes[i];
            if b == b'\r' {
                match bytes.get(i + 1) {
                    Some(b'\n') => {}
                    Some(_) => out.push(b),
                    None => self.held_cr = true,
                }
            } else {
                out.push(b);
            }
            i += 1;
        }
        out
    }

    /// What is held, at the stream's end.
    pub fn finish(&mut self) -> Vec<u8> {
        if std::mem::take(&mut self.held_cr) {
            vec![b'\r']
        } else {
            Vec::new()
        }
    }
}

/// The two streams' events made one: output passes as it comes, a done
/// frame once both streams have shown theirs, with the status the
/// language reads from the run's error output. The error stream's text
/// before anything else of a run loses its leading blank lines.
#[derive(Debug, Default)]
pub struct Merge {
    out_done: bool,
    err_done: bool,
    /// What the run wrote to the error stream.
    errors: String,
}

impl Merge {
    /// The events of one stream (`error`: the standard error's).
    pub fn feed(
        &mut self,
        events: Vec<Event>,
        error: bool,
        status: fn(&str) -> Status,
    ) -> Vec<Event> {
        let mut out = Vec::new();
        for event in events {
            match event {
                Event::Done(_) => {
                    if error {
                        self.err_done = true;
                    } else {
                        self.out_done = true;
                    }
                    if self.out_done && self.err_done {
                        out.push(Event::Done(status(&self.errors)));
                        *self = Merge::default();
                    }
                }
                Event::Output { text, .. } if error => {
                    let text = if self.errors.is_empty() {
                        text.trim_start_matches(['\n', '\r']).to_string()
                    } else {
                        text
                    };
                    if !text.is_empty() {
                        self.errors.push_str(&text);
                        out.push(Event::Output { text, error: true });
                    }
                }
                other => out.push(other),
            }
        }
        out
    }
}

#[cfg(test)]
mod crlf_tests {
    use super::Crlf;

    #[test]
    fn crlf_is_lf_also_across_pieces() {
        let mut c = Crlf::default();
        assert_eq!(c.feed(b"val x: int = 3\r\n> "), b"val x: int = 3\n> ");
        let mut c = Crlf::default();
        let mut all = c.feed(b"a\r");
        all.extend(c.feed(b"\nb\rc\r"));
        all.extend(c.feed(b"d"));
        all.extend(c.feed(b"\r"));
        all.extend(c.finish());
        assert_eq!(all, b"a\nb\rc\rd\r");
        // LF alone passes as it is.
        assert_eq!(Crlf::default().feed(b"x\n\n"), b"x\n\n");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn out(text: &str) -> Event {
        Event::Output {
            text: text.into(),
            error: false,
        }
    }

    fn text_of(events: &[Event]) -> String {
        events
            .iter()
            .map(|e| match e {
                Event::Output { text, .. } => text.clone(),
                Event::Done(_) => "|done|".into(),
                Event::Ready(v) => format!("|ready {v}|"),
                _ => "|?|".into(),
            })
            .collect()
    }

    /// F# Interactive's standard output for a start, two entries and their
    /// sentinels, as seen on `dotnet fsi` 15.2.404 (SDK 10.0.404).
    #[test]
    fn the_prompt_next_to_a_frame_goes() {
        let mut f = PromptFilter::new("> ");
        let mut got = Vec::new();
        got.extend(f.feed(vec![out("\n"), out("> ")]));
        got.extend(f.feed(vec![Event::Ready("F# 10".into())]));
        got.extend(f.feed(vec![
            out("> "),
            out("val x: int = 3\n"),
            out("\n"),
            out("> "),
        ]));
        got.extend(f.feed(vec![Event::Done(Status::Ok)]));
        got.extend(f.feed(vec![out("> hi\nval it: unit = ()\n\n> ")]));
        got.extend(f.feed(vec![Event::Done(Status::Ok)]));
        // An error's run prints the prompt alone; a prompt inside stays.
        got.extend(f.feed(vec![out("> "), out("> ")]));
        got.extend(f.feed(vec![Event::Done(Status::Ok)]));
        got.extend(f.feed(vec![out("> val it: int = 1\n\n> val it: int = 2\n\n> ")]));
        got.extend(f.feed(vec![Event::Done(Status::Ok)]));
        assert_eq!(
            text_of(&got),
            "|ready F# 10|val x: int = 3\n|done|hi\nval it: unit = ()\n|done||done|\
             val it: int = 1\n\n> val it: int = 2\n|done|"
        );
    }

    /// Text that streams out is passed on at once, but for an end that may
    /// be the prompt; cut anywhere it reads the same.
    #[test]
    fn a_stream_cut_anywhere_reads_the_same() {
        let whole = "> line one\nline > two\n\n> ";
        for size in 1..whole.len() {
            let mut f = PromptFilter::new("> ");
            let mut got = Vec::new();
            let bytes = whole.as_bytes();
            for piece in bytes.chunks(size) {
                got.extend(f.feed(vec![out(std::str::from_utf8(piece).unwrap())]));
            }
            got.extend(f.feed(vec![Event::Done(Status::Ok)]));
            assert_eq!(
                text_of(&got),
                "line one\nline > two\n|done|",
                "pieces of {size}"
            );
        }
        let mut f = PromptFilter::new("> ");
        let mut got = f.feed(vec![out("> counting 1\ncounting 2\n")]);
        assert_eq!(text_of(&got), "counting 1\ncounting 2");
        got.extend(f.finish());
        assert_eq!(text_of(&got), "counting 1\ncounting 2\n");
    }

    fn status(errors: &str) -> Status {
        if errors.contains("error") {
            Status::Error
        } else {
            Status::Ok
        }
    }

    #[test]
    fn done_waits_for_both_streams() {
        let mut m = Merge::default();
        let mut got = m.feed(vec![out("a\n"), Event::Done(Status::Ok)], false, status);
        assert_eq!(text_of(&got), "a\n", "the error stream's mark not seen yet");
        got.extend(m.feed(
            vec![
                Event::Output {
                    text: "\n\nstdin(1,1): error FS0039\n".into(),
                    error: true,
                },
                Event::Done(Status::Ok),
            ],
            true,
            status,
        ));
        assert_eq!(text_of(&got), "a\nstdin(1,1): error FS0039\n|done|");
        assert_eq!(got.last(), Some(&Event::Done(Status::Error)));
        // The next run starts clean, its marks in the other order.
        let mut got = m.feed(vec![Event::Done(Status::Ok)], true, status);
        got.extend(m.feed(vec![Event::Done(Status::Ok)], false, status));
        assert_eq!(got, vec![Event::Done(Status::Ok)]);
    }
}
