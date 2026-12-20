//! A workspace's side of packs taking effect while WEEP runs
//! (`pack_live.rs`, `docs/plugins.md`, "What is live"): what a pack that
//! went shows and runs here is taken away (`packs.rs`' `packs_gone`), and
//! when the language table's rows changed, each document's language is
//! detected again, the servers of rows that went or changed are stopped,
//! the documents offered to the servers of the new rows, and the index
//! read again, which says which languages are here and so starts what the
//! new rows and packs bring (rule 4).

use super::*;
use crate::notifications::Level;
use crate::pack_live::{widened_words, Change};

impl Workspace {
    /// The packs were loaded again (`pack_live::follow`).
    pub(crate) fn packs_reloaded(&mut self, change: &Change, cx: &mut Context<Self>) {
        if change.is_empty() {
            // A pack with code enabled whose rows add nothing new, or one
            // refused: what may start now starts.
            self.pack_seams_present(cx);
            self.refresh_plugins(cx);
            return;
        }
        self.packs_gone(&change.gone, cx);
        if change.rows {
            self.languages_changed(cx);
        } else {
            // A pack with code enabled: started once its languages are here.
            self.pack_seams_present(cx);
        }
        self.refresh_plugins(cx);
        cx.notify();
    }

    /// The language table's rows changed.
    fn languages_changed(&mut self, cx: &mut Context<Self>) {
        self.servers_of_rows_gone(cx);
        for doc in self.documents.clone() {
            let path = doc.read(cx).path.clone();
            let changed = doc.update(cx, |d, cx| d.detect_language_again(cx));
            if changed {
                if let Some(path) = &path {
                    self.smart_document_closed(path);
                }
            }
        }
        if self.smart.enabled {
            for doc in self.documents.clone() {
                self.smart_document_opened(&doc, cx);
            }
        }
        self.smart_refresh_editors(cx);
        // The languages here, the tools that wait for one, the build
        // tools' manifests, the toolchains, the frameworks' markers, the
        // packs behind the seams and what they show.
        self.reindex(cx);
    }

    /// The notices of a load: packs turned off for asking more, packs
    /// refused that were not before.
    pub(crate) fn tell_reload(
        &mut self,
        widened: &[(String, String)],
        refusals: &[weep_pack::Refusal],
        cx: &mut Context<Self>,
    ) {
        for (_, name) in widened {
            let (title, text) = widened_words(name);
            self.notify(Level::Info, title, Some(text), cx);
        }
        for refusal in refusals {
            let (title, text) = crate::plugins_view::refusal_words(refusal);
            self.notify(Level::Error, title, Some(text), cx);
        }
    }
}
