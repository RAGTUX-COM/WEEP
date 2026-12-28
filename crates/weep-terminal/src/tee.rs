//! The PTY with a [`Scanner`] on what is read from it (M13): Alacritty's
//! event loop takes any `EventedPty`, and `vte` drops the sequences
//! `status.rs` reads. The bytes go on untouched.
//!
//! What is found is handed out inside the read, before the same bytes reach
//! the parser: the answer to a program's `OSC 7501 ; ?` so goes before the
//! parser's answer to the `CSI c` sent after it, by which the program tells
//! that nobody answered.

use crate::status::{Heard, Scanner};
use alacritty_terminal::event::{OnResize, WindowSize};
use alacritty_terminal::tty::{ChildEvent, EventedPty, EventedReadWrite};
use polling::{Event, PollMode, Poller};
use std::io::{self, Read};
use std::sync::Arc;

pub struct Tee<P, F> {
    pty: P,
    scanner: Scanner,
    heard: F,
}

impl<P, F> Tee<P, F> {
    pub fn new(pty: P, heard: F) -> Tee<P, F> {
        Tee {
            pty,
            scanner: Scanner::default(),
            heard,
        }
    }
}

impl<P: EventedReadWrite, F: FnMut(Heard)> Read for Tee<P, F> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let got = self.pty.reader().read(buf)?;
        self.scanner.read(&buf[..got], &mut self.heard);
        Ok(got)
    }
}

impl<P: EventedReadWrite, F: FnMut(Heard)> EventedReadWrite for Tee<P, F> {
    /// Itself: Windows' pipe cannot be had twice, so the reader borrows it.
    type Reader = Self;
    type Writer = P::Writer;

    unsafe fn register(
        &mut self,
        poll: &Arc<Poller>,
        interest: Event,
        mode: PollMode,
    ) -> io::Result<()> {
        // SAFETY: the caller's promise, on the PTY this one owns.
        unsafe { self.pty.register(poll, interest, mode) }
    }

    fn reregister(
        &mut self,
        poll: &Arc<Poller>,
        interest: Event,
        mode: PollMode,
    ) -> io::Result<()> {
        self.pty.reregister(poll, interest, mode)
    }

    fn deregister(&mut self, poll: &Arc<Poller>) -> io::Result<()> {
        self.pty.deregister(poll)
    }

    fn reader(&mut self) -> &mut Self {
        self
    }

    fn writer(&mut self) -> &mut P::Writer {
        self.pty.writer()
    }
}

impl<P: EventedPty, F: FnMut(Heard)> EventedPty for Tee<P, F> {
    fn next_child_event(&mut self) -> Option<ChildEvent> {
        self.pty.next_child_event()
    }
}

impl<P: OnResize, F> OnResize for Tee<P, F> {
    fn on_resize(&mut self, size: WindowSize) {
        self.pty.on_resize(size);
    }
}
