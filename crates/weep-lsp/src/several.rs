//! One request asked of several servers on one file, of which exactly one
//! answer may be used: a rename (two servers' edits of one text are never
//! laid together) and the link at the caret. Every server is asked at once
//! and [`Turns`] picks the answer: the first in the servers' order that
//! takes the request, once every server before it has refused. A refusal is
//! an answer (`null`, an error); a server that says nothing has not
//! refused, so what a later server would do waits for it: Vue's server
//! would rename a component's tag alone, where the TypeScript server, asked
//! before it and slow, renames its import with it.

/// What the answers so far come to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Turn<T> {
    /// A server before the first that takes it has not answered.
    Wait,
    /// The server at this place, and what it answered.
    Taken(usize, T),
    /// Every server refused.
    Refused,
}

/// The answers of the servers asked, each in its server's place.
#[derive(Clone, Debug)]
pub struct Turns<T> {
    /// `None` while not answered, `Some(None)` for a refusal.
    answers: Vec<Option<Option<T>>>,
    done: bool,
    /// No server is waited for any more ([`Turns::overdue`]).
    overdue: bool,
}

impl<T> Turns<T> {
    pub fn new(asked: usize) -> Turns<T> {
        Turns {
            answers: (0..asked).map(|_| None).collect(),
            done: false,
            overdue: false,
        }
    }

    /// The answer of the server at `place`, `None` a refusal. A server's
    /// first answer counts, and nothing does once the turn was given.
    pub fn answer(&mut self, place: usize, answer: Option<T>) -> Turn<T> {
        if self.done {
            return Turn::Wait;
        }
        match self.answers.get_mut(place) {
            Some(slot @ None) => *slot = Some(answer),
            _ => return Turn::Wait,
        }
        let overdue = self.overdue;
        let first = self.answers.iter().position(|a| match a {
            Some(None) => false,
            None => !overdue,
            Some(Some(_)) => true,
        });
        let Some(first) = first else {
            self.done = self.answers.iter().all(Option::is_some);
            return if self.done { Turn::Refused } else { Turn::Wait };
        };
        self.take(first)
            .map_or(Turn::Wait, |(at, answer)| Turn::Taken(at, answer))
    }

    /// The place of the server being waited for: the first that has not
    /// answered.
    pub fn waits_for(&self) -> Option<usize> {
        let waiting = self.answers.iter().position(Option::is_none);
        waiting.filter(|_| !self.done)
    }

    /// The wait is over, and it does no harm to take a later server's
    /// answer before a silent one's (a link followed, not an edit): the
    /// first there is, else the next that comes.
    pub fn overdue(&mut self) -> Option<(usize, T)> {
        self.overdue = true;
        if self.done {
            return None;
        }
        (0..self.answers.len()).find_map(|at| self.take(at))
    }

    fn take(&mut self, at: usize) -> Option<(usize, T)> {
        let answer = self.answers[at].as_mut()?.take()?;
        self.done = true;
        Some((at, answer))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_server_decides_alone() {
        let mut turns = Turns::new(1);
        assert_eq!(turns.answer(0, Some("a")), Turn::Taken(0, "a"));
        assert_eq!(turns.answer(0, Some("b")), Turn::Wait);
        assert_eq!(Turns::<&str>::new(1).answer(0, None), Turn::Refused);
    }

    #[test]
    fn a_later_server_waits_for_the_ones_before_it_to_refuse() {
        let mut turns = Turns::new(3);
        assert_eq!(turns.answer(1, Some("vue")), Turn::Wait);
        assert_eq!(turns.waits_for(), Some(0));
        assert_eq!(turns.answer(0, None), Turn::Taken(1, "vue"));
        // The third's answer comes to nothing.
        assert_eq!(turns.answer(2, Some("late")), Turn::Wait);
        assert_eq!(turns.waits_for(), None);
        // The first in the order wins, whoever came first.
        let mut turns = Turns::new(2);
        assert_eq!(turns.answer(1, Some("vue")), Turn::Wait);
        assert_eq!(turns.answer(0, Some("types")), Turn::Taken(0, "types"));
        assert_eq!(turns.overdue(), None);
    }

    #[test]
    fn all_refusing_is_said_once() {
        let mut turns = Turns::<()>::new(2);
        assert_eq!(turns.answer(1, None), Turn::Wait);
        // Said twice by one server: its first word counts.
        assert_eq!(turns.answer(1, None), Turn::Wait);
        assert_eq!(turns.answer(0, None), Turn::Refused);
        assert_eq!(turns.answer(0, None), Turn::Wait);
        assert_eq!(turns.answer(7, None), Turn::Wait);
    }

    #[test]
    fn silence_is_no_refusal() {
        let mut turns = Turns::new(2);
        assert_eq!(turns.answer(1, Some("vue")), Turn::Wait);
        assert_eq!(turns.waits_for(), Some(0));
        // Overdue: a link may be taken from the one that did answer, once.
        assert_eq!(turns.overdue(), Some((1, "vue")));
        assert_eq!(turns.overdue(), None);
        assert_eq!(turns.answer(0, Some("late")), Turn::Wait);
        // Nothing there yet: the next that takes it, whoever is silent.
        let mut turns = Turns::new(3);
        assert_eq!(turns.answer(1, None), Turn::Wait);
        assert_eq!(turns.overdue(), None);
        assert_eq!(turns.answer(2, Some("late")), Turn::Taken(2, "late"));
        let mut turns = Turns::<()>::new(2);
        assert_eq!(turns.overdue(), None);
        assert_eq!(turns.answer(1, None), Turn::Wait);
        assert_eq!(turns.answer(0, None), Turn::Refused);
    }
}
