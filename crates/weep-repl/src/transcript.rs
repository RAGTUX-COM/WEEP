//! What a console shows, top to bottom, as plain data: the interpreter's
//! version line, a block per entry run (its input, what it wrote, how it
//! ended and how long it took), lines said by the console itself (an exit,
//! a restart). The app paints it in the Debugger Console's form.
//!
//! Output is kept as rows: a piece of text without a line break goes on
//! the row it continues, if that row is of the same stream; a carriage
//! return is dropped. Past [`Transcript::MAX_ROWS`] output rows (an
//! estimate) the oldest blocks' rows go, a line saying so in their place.

use crate::frame::Status;
use std::time::Duration;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Item {
    /// The interpreter's version line, and the program that runs.
    Banner(String),
    /// A line of the console's own (`text.secondary`).
    Note(String),
    Block(Block),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Block {
    /// As typed or sent, several lines included.
    pub input: String,
    pub rows: Vec<Row>,
    /// `None` while it runs.
    pub status: Option<Status>,
    pub elapsed: Option<Duration>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub text: String,
    /// From the error stream.
    pub error: bool,
    /// The code's question (`input()`'s prompt, the answer after it).
    pub asked: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Transcript {
    pub items: Vec<Item>,
    /// The last row is open: the next text of its stream goes on it.
    open: bool,
    /// Output rows in all blocks, for the cap.
    rows: usize,
}

impl Transcript {
    /// Output rows kept (estimate).
    pub const MAX_ROWS: usize = 20_000;

    pub fn banner(&mut self, text: &str) {
        self.items.push(Item::Banner(text.trim_end().to_string()));
        self.open = false;
    }

    pub fn note(&mut self, text: &str) {
        self.items.push(Item::Note(text.to_string()));
        self.open = false;
    }

    /// An entry starts running.
    pub fn begin(&mut self, input: &str) {
        self.items.push(Item::Block(Block {
            input: input.trim_end().to_string(),
            rows: Vec::new(),
            status: None,
            elapsed: None,
        }));
        self.open = false;
    }

    /// The block that runs; text that comes with none (the process's own
    /// error output at its start) gets a block without input.
    fn current(&mut self) -> &mut Block {
        let running = matches!(self.items.last(), Some(Item::Block(b)) if b.status.is_none());
        if !running {
            self.items.push(Item::Block(Block {
                input: String::new(),
                rows: Vec::new(),
                status: Some(Status::Ok),
                elapsed: None,
            }));
            self.open = false;
        }
        match self.items.last_mut() {
            Some(Item::Block(b)) => b,
            _ => unreachable!(),
        }
    }

    /// Text the code wrote.
    pub fn output(&mut self, text: &str, error: bool) {
        self.write(text, error, false);
    }

    fn write(&mut self, text: &str, error: bool, asked: bool) {
        if text.is_empty() {
            return;
        }
        let open = self.open;
        let block = self.current();
        let mut added = 0;
        let ends_open = !text.ends_with('\n');
        let text = text.strip_suffix('\n').unwrap_or(text);
        for (i, piece) in text.split('\n').enumerate() {
            let piece = piece.replace('\r', "");
            let joins = i == 0
                && open
                && block
                    .rows
                    .last()
                    .is_some_and(|r| r.error == error && r.asked == asked);
            if joins {
                block.rows.last_mut().unwrap().text.push_str(&piece);
            } else {
                block.rows.push(Row {
                    text: piece,
                    error,
                    asked,
                });
                added += 1;
            }
        }
        self.open = ends_open;
        self.rows += added;
        self.trim();
    }

    /// The code asks for a line: its prompt as an open row.
    pub fn asked(&mut self, prompt: &str) {
        self.write(prompt, false, true);
        self.open = true;
    }

    /// The line typed for it, after the prompt.
    pub fn answered(&mut self, line: &str) {
        self.write(&format!("{line}\n"), false, true);
    }

    /// The running entry ended.
    pub fn done(&mut self, status: Status, elapsed: Duration) {
        if let Some(Item::Block(b)) = self.items.last_mut() {
            if b.status.is_none() {
                b.status = Some(status);
                b.elapsed = Some(elapsed);
            }
        }
        self.open = false;
    }

    /// The process ended: a running entry ends with it (as an error), and
    /// the console says the exit, in the run tool's words.
    pub fn exited(&mut self, code: Option<i32>) {
        for item in self.items.iter_mut().rev() {
            if let Item::Block(b) = item {
                if b.status.is_none() {
                    b.status = Some(Status::Error);
                }
                break;
            }
        }
        self.note(&exit_words(code));
    }

    /// Whether an entry runs.
    pub fn running(&self) -> bool {
        self.items
            .iter()
            .rev()
            .find_map(|i| match i {
                Item::Block(b) => Some(b.status.is_none()),
                _ => None,
            })
            .unwrap_or(false)
    }

    fn trim(&mut self) {
        if self.rows <= Self::MAX_ROWS {
            return;
        }
        let mut over = self.rows - Self::MAX_ROWS;
        let mut dropped = 0;
        for item in &mut self.items {
            if over == 0 {
                break;
            }
            if let Item::Block(b) = item {
                let n = over.min(b.rows.len());
                b.rows.drain(..n);
                over -= n;
                dropped += n;
            }
        }
        self.rows -= dropped;
        if !matches!(self.items.first(), Some(Item::Note(n)) if n.starts_with("Older output")) {
            self.items
                .insert(0, Item::Note("Older output was dropped".to_string()));
        }
    }
}

/// The run tool's words for a process's end.
pub fn exit_words(code: Option<i32>) -> String {
    match code {
        Some(code) => format!("Process finished with exit code {code}"),
        None => "Process finished".to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows(t: &Transcript) -> Vec<(String, bool)> {
        t.items
            .iter()
            .flat_map(|i| match i {
                Item::Block(b) => b.rows.iter().map(|r| (r.text.clone(), r.error)).collect(),
                _ => Vec::new(),
            })
            .collect()
    }

    #[test]
    fn output_pieces_make_rows() {
        let mut t = Transcript::default();
        t.banner("Python 3.13.18\n");
        t.begin("for i in range(2):\n    print(i, end='')\n");
        assert!(t.running());
        t.output("0", false);
        t.output("1\nnext\r\n", false);
        t.output("Trace", true);
        t.output("back\n", true);
        t.output("after\n", false);
        t.done(Status::Error, Duration::from_millis(3));
        assert!(!t.running());
        assert_eq!(
            rows(&t),
            vec![
                ("01".into(), false),
                ("next".into(), false),
                ("Traceback".into(), true),
                ("after".into(), false)
            ]
        );
        match &t.items[1] {
            Item::Block(b) => {
                assert_eq!(b.input, "for i in range(2):\n    print(i, end='')");
                assert_eq!(b.status, Some(Status::Error));
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn a_question_and_its_answer_share_a_row() {
        let mut t = Transcript::default();
        t.begin("input('Name? ')");
        t.asked("Name? ");
        t.answered("Ada");
        t.output("'Ada'\n", false);
        assert_eq!(
            rows(&t),
            vec![("Name? Ada".into(), false), ("'Ada'".into(), false)]
        );
    }

    #[test]
    fn an_exit_ends_the_running_entry_and_is_said() {
        let mut t = Transcript::default();
        t.output("early\n", true);
        t.begin("exit(3)");
        t.exited(Some(3));
        assert!(!t.running());
        assert_eq!(
            t.items.last(),
            Some(&Item::Note("Process finished with exit code 3".into()))
        );
        assert_eq!(exit_words(None), "Process finished");
        assert_eq!(rows(&t), vec![("early".into(), true)]);
    }

    #[test]
    fn the_oldest_rows_go_past_the_cap() {
        let mut t = Transcript::default();
        t.begin("big");
        for i in 0..Transcript::MAX_ROWS + 10 {
            t.output(&format!("{i}\n"), false);
        }
        let r = rows(&t);
        assert_eq!(r.len(), Transcript::MAX_ROWS);
        assert_eq!(r[0].0, "10");
        assert!(matches!(&t.items[0], Item::Note(n) if n.starts_with("Older")));
    }
}
