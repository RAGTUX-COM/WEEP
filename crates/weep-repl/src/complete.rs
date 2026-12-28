//! Completion in a console's field (2026-12-24, `docs/python.md`, "The
//! console's leftovers"), as plain data: no language is named. The names
//! come from the running process itself ([`crate::Session::complete`],
//! answered by [`crate::Event::Completions`]: Python's driver asks
//! `rlcompleter` about the live namespace), so what completes is what the
//! console has now, which no language server knows.
//!
//! Tab in the field asks when the text before the caret ends in a word
//! ([`asks`]); else it indents, as before. One name goes into the field at
//! once; several are shown as a list above the field, the text first taken
//! as far as they all agree ([`Completion::open`]). Typing narrows the list
//! ([`Completion::narrow`]), Up and Down choose, Enter or Tab takes the
//! chosen name, Escape closes.

/// Whether Tab asks for completions rather than indenting: the text ends
/// in a dotted name (`pri`, `os.pa`, `os.`), one that starts with a
/// letter or `_`. After a call or an index (`f(a).`, `d[0].`) nothing is
/// asked: the value would have to be computed to know its names, which
/// the interpreter's own Tab does not do either.
pub fn asks(text: &str) -> bool {
    let word = word_at_end(text);
    word.chars()
        .next()
        .is_some_and(|c| c.is_alphabetic() || c == '_')
        && !word.contains("..")
}

/// The word at the end of `text`: its last run of letters, digits, `_`
/// and `.` (a dotted name whole: `os.pa`), as Python's driver cuts it.
pub fn word_at_end(text: &str) -> &str {
    let start = text
        .char_indices()
        .rev()
        .take_while(|(_, c)| c.is_alphanumeric() || *c == '_' || *c == '.')
        .last()
        .map_or(text.len(), |(i, _)| i);
    &text[start..]
}

/// What a row shows of a name: its last part (`path` of `os.path`).
pub fn label(item: &str) -> &str {
    item.rsplit('.').next().unwrap_or(item)
}

/// The list of names that complete the word at the field's end.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Completion {
    /// The field's text before the word.
    base: String,
    /// Every name the process gave, each whole (`os.path`).
    all: Vec<String>,
    /// Those that still start with what is typed, in the process's order.
    shown: Vec<String>,
    selected: usize,
}

/// What an answer does to the field.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Opened {
    /// One name: it is the field's text now.
    Insert(String),
    /// Several: the field's text (taken as far as they agree) and the
    /// list.
    List(String, Completion),
}

impl Completion {
    /// How many rows the list shows at once (estimate).
    pub const ROWS: usize = 8;

    /// The answer `items` for `word`, against the field's `text` now:
    /// `None` when nothing completes it, or the text no longer ends in
    /// that word (the answer is late).
    pub fn open(text: &str, word: &str, items: Vec<String>) -> Option<Opened> {
        let base = text.strip_suffix(word)?;
        if word.is_empty() || word_at_end(text) != word {
            return None;
        }
        let items: Vec<String> = items.into_iter().filter(|i| i.starts_with(word)).collect();
        match items.as_slice() {
            [] => None,
            [one] => Some(Opened::Insert(format!("{base}{one}"))),
            _ => {
                let common = common_prefix(&items);
                let text = format!("{base}{common}");
                Some(Opened::List(
                    text,
                    Completion {
                        base: base.to_string(),
                        shown: items.clone(),
                        all: items,
                        selected: 0,
                    },
                ))
            }
        }
    }

    /// The field's text changed to `text`: the names that still start with
    /// its word stay. `false` when none does or the text left the word
    /// (the list closes).
    pub fn narrow(&mut self, text: &str) -> bool {
        let Some(typed) = text.strip_prefix(self.base.as_str()) else {
            return false;
        };
        if typed.is_empty() || word_at_end(text) != typed {
            return false;
        }
        let chosen = self.shown.get(self.selected).cloned();
        self.shown = self
            .all
            .iter()
            .filter(|i| i.starts_with(typed))
            .cloned()
            .collect();
        // The one name left, typed whole, needs no list.
        if self.shown.is_empty() || (self.shown.len() == 1 && self.shown[0] == typed) {
            return false;
        }
        self.selected = chosen
            .and_then(|c| self.shown.iter().position(|i| *i == c))
            .unwrap_or(0);
        true
    }

    pub fn items(&self) -> &[String] {
        &self.shown
    }

    pub fn selected(&self) -> usize {
        self.selected
    }

    /// Up and Down, round the ends.
    pub fn step(&mut self, down: bool) {
        let n = self.shown.len();
        if n == 0 {
            return;
        }
        self.selected = match down {
            true => (self.selected + 1) % n,
            false => (self.selected + n - 1) % n,
        };
    }

    pub fn select(&mut self, index: usize) {
        if index < self.shown.len() {
            self.selected = index;
        }
    }

    /// The field's text with the chosen name taken.
    pub fn taken(&self) -> String {
        match self.shown.get(self.selected) {
            Some(item) => format!("{}{item}", self.base),
            None => self.base.clone(),
        }
    }

    /// The rows in view: [`Completion::ROWS`] at most, the chosen one
    /// among them, kept toward the middle.
    pub fn window(&self) -> std::ops::Range<usize> {
        let n = self.shown.len();
        if n <= Self::ROWS {
            return 0..n;
        }
        let start = self
            .selected
            .saturating_sub(Self::ROWS / 2)
            .min(n - Self::ROWS);
        start..start + Self::ROWS
    }
}

/// What every one of `items` starts with.
fn common_prefix(items: &[String]) -> String {
    let Some(first) = items.first() else {
        return String::new();
    };
    let mut len = first.len();
    for item in &items[1..] {
        len = first
            .char_indices()
            .zip(item.chars())
            .take_while(|((i, a), b)| *i < len && a == b)
            .map(|((i, a), _)| i + a.len_utf8())
            .last()
            .unwrap_or(0);
    }
    first[..len].to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(items: &[&str]) -> Vec<String> {
        items.iter().map(|i| i.to_string()).collect()
    }

    #[test]
    fn tab_asks_after_a_word_and_indents_elsewhere() {
        for text in [
            "pri",
            "x = os.pa",
            "os.",
            "a.b._c",
            "caf\u{e9}",
            "    ret",
            "_x",
        ] {
            assert!(asks(text), "{text:?}");
        }
        for text in [
            "", "    ", "x = ", "f(", "1.", "3", "x..", "'a' ", ".", "f(a)._", "d[0].",
        ] {
            assert!(!asks(text), "{text:?}");
        }
        assert_eq!(word_at_end("x = os.pa"), "os.pa");
        assert_eq!(word_at_end("f(a)."), ".");
        assert_eq!(word_at_end("x = "), "");
        assert_eq!(label("os.path"), "path");
        assert_eq!(label("print"), "print");
    }

    #[test]
    fn one_name_is_taken_and_several_are_listed() {
        assert_eq!(
            Completion::open("x = pri", "pri", names(&["print"])),
            Some(Opened::Insert("x = print".into()))
        );
        assert_eq!(Completion::open("x = pri", "pri", Vec::new()), None);
        // A late answer: the field moved on.
        assert_eq!(Completion::open("x = prin", "pri", names(&["print"])), None);
        assert_eq!(Completion::open("pri ", "pri", names(&["print"])), None);
        let Some(Opened::List(text, mut list)) = Completion::open(
            "y = os.p",
            "os.p",
            names(&["os.pardir", "os.path", "os.pathsep", "os.pipe", "nonsense"]),
        ) else {
            panic!("a list");
        };
        // Nothing more is shared than `os.p`.
        assert_eq!(text, "y = os.p");
        assert_eq!(list.items().len(), 4);
        assert_eq!(list.taken(), "y = os.pardir");
        list.step(false);
        assert_eq!(list.taken(), "y = os.pipe");
        list.step(true);
        list.step(true);
        assert_eq!(list.taken(), "y = os.path");
        // Typing narrows and keeps the chosen name where it stays.
        assert!(list.narrow("y = os.pat"));
        assert_eq!(list.items(), ["os.path", "os.pathsep"]);
        assert_eq!(list.taken(), "y = os.path");
        // Deleting widens again.
        assert!(list.narrow("y = os.p"));
        assert_eq!(list.items().len(), 4);
        assert_eq!(list.taken(), "y = os.path");
        assert!(list.narrow("y = os.paths"));
        assert_eq!(list.taken(), "y = os.pathsep");
        // Typed whole, a name nothing has, the word left: closed.
        assert!(!list.clone().narrow("y = os.pathsep"));
        assert!(!list.clone().narrow("y = os.px"));
        assert!(!list.clone().narrow("y = os.path "));
        assert!(!list.clone().narrow("y = "));
        assert!(!list.clone().narrow("z"));
    }

    #[test]
    fn the_text_goes_as_far_as_the_names_agree() {
        let Some(Opened::List(text, list)) =
            Completion::open("ra", "ra", names(&["range_a", "range_b", "range\u{e9}"]))
        else {
            panic!("a list");
        };
        assert_eq!(text, "range");
        assert_eq!(list.items().len(), 3);
    }

    #[test]
    fn the_window_keeps_the_chosen_row_in_view() {
        let items: Vec<String> = (0..20).map(|i| format!("n{i:02}")).collect();
        let Some(Opened::List(_, mut list)) = Completion::open("n", "n", items) else {
            panic!("a list");
        };
        assert_eq!(list.window(), 0..8);
        list.select(10);
        assert_eq!(list.window(), 6..14);
        list.select(19);
        assert_eq!(list.window(), 12..20);
        list.step(true);
        assert_eq!(list.selected(), 0);
        assert_eq!(list.window(), 0..8);
    }
}
