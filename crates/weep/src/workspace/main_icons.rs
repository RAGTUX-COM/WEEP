//! C and C++ (`docs/c-cpp.md`): a run icon on a source file's `main`, where
//! no language server names a file's programs (clangd names none). The
//! entry point is the syntax tree's (`SyntaxTree::entry_points`: a `main`
//! at the file's top level; C#'s static `Main` or its first top-level
//! statement, F#'s `[<EntryPoint>]`, an F# script's first line,
//! `pack::program_entries`); what it starts is the build tool's or the
//! language's to say (`pack::program_launch`: CMake's executable target
//! that compiles the file; the .NET project that holds it, a script, a
//! file-based program), read from files when the file opens and when it
//! is saved, never at every edit. The icons follow edits (their anchors move through the
//! edit log) and are placed anew 250 ms after the last one. They take the
//! document's server slot (`Document::set_run_icons`), which no server
//! fills for these languages; Smart Mode going off clears that slot, and
//! the icons are put back.
//!
//! The Go pack's leftovers: a line of the text that starts something by
//! itself is a place too (`pack::line_places`: `//go:generate`), read from
//! the text at each refresh, no file read for it.
//!
//! Rule 4: nothing is read for a file of another language, and nothing
//! starts until the user clicks the icon.

use super::*;
use crate::document::DocumentEvent;
use crate::run_icons::{place_icons, RunIcons};
use gpui::Subscription;
use std::collections::HashMap;
use weep_cargo::build::{Launch, Place};

struct Watched {
    _events: Subscription,
    _cleared: Subscription,
    epoch: u64,
    /// What the icon starts, read when the file opened or was saved.
    launch: Option<Launch>,
}

#[derive(Default)]
pub(super) struct State {
    docs: HashMap<EntityId, Watched>,
}

impl Workspace {
    /// A document opened: watched when its language's programs are built
    /// by a build tool.
    pub(super) fn main_icons_document_opened(
        &mut self,
        doc: &Entity<Document>,
        cx: &mut Context<Self>,
    ) {
        let Some(path) = doc.read(cx).path.clone() else {
            return;
        };
        if !crate::pack::runs_programs(&path) {
            return;
        }
        let events = cx.subscribe(doc, |this, doc, event: &DocumentEvent, cx| match event {
            DocumentEvent::Changed => this.main_icons_later(&doc, cx),
            DocumentEvent::Saved => {
                this.main_icons_read(&doc, cx);
                this.main_icons_refresh(&doc, cx);
            }
            DocumentEvent::StatusChanged => {}
        });
        let cleared = cx.observe(doc, |this, doc, cx| {
            if !doc.read(cx).has_run_icons() {
                this.main_icons_refresh(&doc, cx);
            }
        });
        let documents = &self.documents;
        let docs = &mut self.main_icons.docs;
        docs.retain(|id, _| documents.iter().any(|d| d.entity_id() == *id));
        docs.insert(
            doc.entity_id(),
            Watched {
                _events: events,
                _cleared: cleared,
                epoch: 0,
                launch: None,
            },
        );
        self.main_icons_read(doc, cx);
        self.main_icons_refresh(doc, cx);
    }

    /// Reads what the file's `main` starts (the build tool's files).
    fn main_icons_read(&mut self, doc: &Entity<Document>, cx: &mut Context<Self>) {
        let Some(path) = doc.read(cx).path.clone() else {
            return;
        };
        let launch = crate::pack::program_launch(&path, &self.root);
        if let Some(w) = self.main_icons.docs.get_mut(&doc.entity_id()) {
            w.launch = launch;
        }
    }

    fn main_icons_later(&mut self, doc: &Entity<Document>, cx: &mut Context<Self>) {
        let Some(watched) = self.main_icons.docs.get_mut(&doc.entity_id()) else {
            return;
        };
        watched.epoch += 1;
        let epoch = watched.epoch;
        let doc = doc.downgrade();
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(250))
                .await;
            let _ = this.update(cx, |this, cx| {
                let Some(doc) = doc.upgrade() else { return };
                let last = this
                    .main_icons
                    .docs
                    .get(&doc.entity_id())
                    .is_some_and(|w| w.epoch == epoch);
                if last {
                    this.main_icons_refresh(&doc, cx);
                }
            });
        })
        .detach();
    }

    /// The document's `main` as its run icon, and the lines of its text
    /// that start something themselves (`pack::line_places`: a Go file's
    /// `//go:generate` lines).
    fn main_icons_refresh(&mut self, doc: &Entity<Document>, cx: &mut Context<Self>) {
        let Some(watched) = self.main_icons.docs.get(&doc.entity_id()) else {
            return;
        };
        let launch = watched.launch.clone();
        let root = self.root.clone();
        doc.update(cx, |d, cx| {
            let Some(path) = d.path.clone() else { return };
            let text = d.buffer.text();
            let entries = match (&launch, d.syntax()) {
                (Some(_), Some(tree)) => crate::pack::program_entries(&path, tree, &text),
                _ => Vec::new(),
            };
            let buffer = &d.buffer;
            let mut places: Vec<Place> = Vec::new();
            if let Some(launch) = &launch {
                places.extend(entries.into_iter().map(|bytes| Place {
                    name: buffer.byte_to_char(bytes.start)..buffer.byte_to_char(bytes.end),
                    launch: launch.clone(),
                }));
            }
            places.extend(crate::pack::line_places(&path, &root, &text));
            if places.is_empty() && !d.has_run_icons() {
                return;
            }
            let icons = RunIcons::of_places(&path, d.buffer.version(), place_icons(places));
            d.set_run_icons(icons, cx);
        });
    }
}
