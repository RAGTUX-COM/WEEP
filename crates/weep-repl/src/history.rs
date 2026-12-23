//! The entries typed into a console, oldest first, walked with Up and Down
//! as a shell's history is: Up from the field's text goes to the entry
//! before, Down back toward the text the walk started from, which comes
//! back as it was. An entry is the whole entry, several lines included.
//! The same entry twice in a row is kept once; the oldest go past
//! [`History::LIMIT`] (an estimate).

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct History {
    entries: Vec<String>,
    /// The entry shown while walking.
    at: Option<usize>,
    /// What was in the field when the walk started.
    draft: String,
}

impl History {
    /// How many entries a console keeps (estimate).
    pub const LIMIT: usize = 1000;

    /// From entries kept elsewhere, oldest first.
    pub fn from_entries(entries: Vec<String>) -> History {
        let mut h = History::default();
        for e in entries {
            h.push(&e);
        }
        h
    }

    pub fn entries(&self) -> &[String] {
        &self.entries
    }

    /// Remembers an entry run (blank ones not) and ends the walk.
    pub fn push(&mut self, entry: &str) {
        let entry = entry.trim_end();
        self.reset();
        if entry.trim().is_empty() || self.entries.last().map(String::as_str) == Some(entry) {
            return;
        }
        self.entries.push(entry.to_string());
        if self.entries.len() > Self::LIMIT {
            let over = self.entries.len() - Self::LIMIT;
            self.entries.drain(..over);
        }
    }

    /// Up: the entry before the one shown, `current` kept as the draft when
    /// the walk starts. `None` at the oldest (the field stays).
    pub fn up(&mut self, current: &str) -> Option<String> {
        let next = match self.at {
            None => {
                if self.entries.is_empty() {
                    return None;
                }
                self.draft = current.to_string();
                self.entries.len() - 1
            }
            Some(0) => return None,
            Some(i) => i - 1,
        };
        self.at = Some(next);
        Some(self.entries[next].clone())
    }

    /// Down: the entry after the one shown, then the draft. `None` when not
    /// walking.
    pub fn down(&mut self) -> Option<String> {
        let i = self.at?;
        if i + 1 < self.entries.len() {
            self.at = Some(i + 1);
            Some(self.entries[i + 1].clone())
        } else {
            self.at = None;
            Some(std::mem::take(&mut self.draft))
        }
    }

    /// Whether Up or Down walked away from the draft.
    pub fn walking(&self) -> bool {
        self.at.is_some()
    }

    /// Ends the walk (an edit, a run).
    pub fn reset(&mut self) {
        self.at = None;
        self.draft.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn up_and_down_walk_and_give_the_draft_back() {
        let mut h = History::default();
        assert_eq!(h.up("x"), None);
        h.push("a = 1");
        h.push("for i in range(3):\n    print(i)\n");
        h.push("for i in range(3):\n    print(i)");
        h.push("   ");
        assert_eq!(h.entries().len(), 2, "{:?}", h.entries());
        assert_eq!(
            h.up("dra").as_deref(),
            Some("for i in range(3):\n    print(i)")
        );
        assert_eq!(h.up("ignored").as_deref(), Some("a = 1"));
        assert_eq!(h.up("ignored"), None);
        assert!(h.walking());
        assert_eq!(
            h.down().as_deref(),
            Some("for i in range(3):\n    print(i)")
        );
        assert_eq!(h.down().as_deref(), Some("dra"));
        assert_eq!(h.down(), None);
        assert!(!h.walking());
    }

    #[test]
    fn the_oldest_go_past_the_limit() {
        let mut h = History::default();
        for i in 0..History::LIMIT + 5 {
            h.push(&format!("x = {i}"));
        }
        assert_eq!(h.entries().len(), History::LIMIT);
        assert_eq!(h.entries()[0], "x = 5");
        let again = History::from_entries(h.entries().to_vec());
        assert_eq!(again.entries(), h.entries());
    }
}
