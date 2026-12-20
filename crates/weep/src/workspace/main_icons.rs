//! C and C++ (`docs/c-cpp.md`): a run icon on a source file's `main`, where
//! no language server names a file's programs (clangd names none). The
//! function is the syntax tree's (`weep_syntax`'s symbols: a `main` at the
//! file's top level); what it starts is the build tool's to say
//! (`pack::program_launch`: CMake's executable target that compiles the
//! file), read from files when the file opens and when it is saved, never
//! at every edit. The icons follow edits (their anchors move through the
//! edit log) and are placed anew 250 ms after the last one. They take the
//! document's server slot (`Document::set_run_icons`), which no server
//! fills for these languages; Smart Mode going off clears that slot, and
//! the icons are put back.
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

/// The chars of each top-level `main`'s name in `text`.
fn mains(
    symbols: &[weep_syntax::Symbol],
    buffer: &weep_text::Buffer,
) -> Vec<std::ops::Range<usize>> {
    symbols
        .iter()
        .filter(|s| s.depth == 0 && s.name == "main" && s.kind == weep_syntax::SymbolKind::Function)
        .map(|s| buffer.byte_to_char(s.range.start)..buffer.byte_to_char(s.range.end))
        .collect()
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

    /// The document's `main` as its run icon.
    fn main_icons_refresh(&mut self, doc: &Entity<Document>, cx: &mut Context<Self>) {
        let Some(launch) = self
            .main_icons
            .docs
            .get(&doc.entity_id())
            .and_then(|w| w.launch.clone())
        else {
            return;
        };
        doc.update(cx, |d, cx| {
            let Some(path) = d.path.clone() else { return };
            let text = d.buffer.text();
            let Some(symbols) = d.syntax().map(|tree| tree.symbols(&text)) else {
                return;
            };
            let places: Vec<Place> = mains(&symbols, &d.buffer)
                .into_iter()
                .map(|name| Place {
                    name,
                    launch: launch.clone(),
                })
                .collect();
            if places.is_empty() && !d.has_run_icons() {
                return;
            }
            let icons = RunIcons::of_places(&path, d.buffer.version(), place_icons(places));
            d.set_run_icons(icons, cx);
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_top_level_main_is_a_program() {
        let text = "namespace x { int main() { return 1; } }\nstruct S { int main(); };\nint helper(void);\nint main(int argc, char **argv) {\n  return helper();\n}\n";
        let tree = weep_syntax::SyntaxTree::parse(weep_syntax::Language::Cpp, text).unwrap();
        let symbols = tree.symbols(text);
        let buffer = weep_text::Buffer::new(text);
        let found = mains(&symbols, &buffer);
        assert_eq!(found.len(), 1);
        let chars: Vec<char> = text.chars().collect();
        assert_eq!(chars[found[0].clone()].iter().collect::<String>(), "main");
        assert_eq!(buffer.offset_to_point(found[0].start).row, 3);
        let c = "int main(void) { return 0; }\n";
        let tree = weep_syntax::SyntaxTree::parse(weep_syntax::Language::C, c).unwrap();
        assert_eq!(mains(&tree.symbols(c), &weep_text::Buffer::new(c)).len(), 1);
    }
}
