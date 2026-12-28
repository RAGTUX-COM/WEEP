//! A statement's parameters asked for before it runs (the databases pack,
//! step 18): every run a SQL file, its gutter, the query history or an
//! explain starts goes through [`Workspace::ask_then_run`], which opens the
//! form (`params_form.rs`) when a statement of it has parameters
//! (`weep_db::params`) and sends the run once it is answered.
//!
//! What was typed is remembered for each file while WEEP runs, in memory
//! alone, so a value that is a secret is never written: the log, the query
//! history and a result's title hold the statement as written, with its
//! markers. (A database's own error may quote a value; the log shows its
//! words, the history keeps its code alone.)

use super::console::Piece;
use super::*;
use crate::database_store::ConnectionId;
use crate::params_form::{ParamsEvent, ParamsPopup};
use std::collections::HashMap;
use weep_db::params::{self, Slot};
use weep_db::plan::Form;

/// The run that waits for the form.
pub(super) struct Waiting {
    connection: ConnectionId,
    path: Option<PathBuf>,
    pieces: Vec<Piece>,
    explain: Option<Form>,
    /// The file's version the pieces' ranges are of.
    version: u64,
}

/// The form that is up, and its run.
pub(super) type ParamsForm = Option<(Entity<ParamsPopup>, Waiting)>;

/// What was typed, by file (none: the query history's runs), then by
/// `Slot::key`.
pub(super) type Typed = HashMap<Option<PathBuf>, HashMap<String, String>>;

/// The slots with what was last typed for each.
fn prefilled(slots: Vec<Slot>, typed: Option<&HashMap<String, String>>) -> Vec<(Slot, String)> {
    slots
        .into_iter()
        .map(|slot| {
            let text = typed.and_then(|typed| typed.get(&slot.key));
            let text = text.cloned().unwrap_or_default();
            (slot, text)
        })
        .collect()
}

impl Workspace {
    /// Runs the statements, their parameters' values asked for first where
    /// they have any.
    pub(super) fn ask_then_run(
        &mut self,
        connection: ConnectionId,
        path: Option<PathBuf>,
        pieces: Vec<Piece>,
        explain: Option<Form>,
        cx: &mut Context<Self>,
    ) {
        let info = self.databases.store.read(cx).info(&connection);
        let slots = info.map_or_else(Vec::new, |info| {
            let texts: Vec<&str> = pieces.iter().map(|piece| piece.sql.as_str()).collect();
            params::slots(&texts, &info.driver)
        });
        // Another run takes the form's place, what it holds remembered.
        self.close_params(cx);
        if slots.is_empty() {
            let pieces = pieces.into_iter().map(|piece| (piece, Vec::new()));
            self.start_batch(connection, path, pieces.collect(), None, explain, cx);
            return;
        }
        let rows = prefilled(slots, self.console.typed.get(&path));
        let version = path
            .as_deref()
            .and_then(|path| self.console_document(path, cx))
            .map_or(0, |doc| doc.read(cx).buffer.version());
        let form = cx.new(|cx| ParamsPopup::new(rows, cx));
        cx.subscribe(&form, |this, form, event: &ParamsEvent, cx| {
            if this.console.params.as_ref().map(|p| &p.0) != Some(&form) {
                return;
            }
            let texts = form.read(cx).texts(cx);
            let slots = form.read(cx).slots();
            let Some(waiting) = this.close_params(cx) else {
                return;
            };
            this.focus_active_editor(cx);
            if *event == ParamsEvent::Run {
                this.run_with(waiting, &slots, &texts, cx);
            }
        })
        .detach();
        let handle = form.read(cx).focus_handle(cx);
        let waiting = Waiting {
            connection,
            path,
            pieces,
            explain,
            version,
        };
        self.console.params = Some((form, waiting));
        self.focus_later(handle, cx);
        cx.notify();
    }

    /// Takes the form away and remembers what was typed in it.
    fn close_params(&mut self, cx: &mut Context<Self>) -> Option<Waiting> {
        let (form, waiting) = self.console.params.take()?;
        let form = form.read(cx);
        let keys = form.slots().into_iter().map(|slot| slot.key);
        let typed: Vec<(String, String)> = keys.zip(form.texts(cx)).collect();
        self.console
            .typed
            .entry(waiting.path.clone())
            .or_default()
            .extend(typed);
        cx.notify();
        Some(waiting)
    }

    fn run_with(
        &mut self,
        waiting: Waiting,
        slots: &[Slot],
        texts: &[String],
        cx: &mut Context<Self>,
    ) {
        let Waiting {
            connection,
            path,
            mut pieces,
            explain,
            version,
        } = waiting;
        // The file may have been edited under the form: the statements run
        // as they were, and are where their text went.
        let edits = path
            .as_deref()
            .and_then(|path| self.console_edits_since(path, version, cx));
        for piece in &mut pieces {
            if let Some(edits) = &edits {
                piece.range = console::follow(piece.range.clone(), edits).0;
            }
        }
        let values = params::values(slots, texts, pieces.len());
        let pieces = pieces.into_iter().zip(values).collect();
        self.start_batch(connection, path, pieces, None, explain, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use weep_db::Driver;

    #[test]
    fn a_field_starts_with_what_was_last_typed_for_it() {
        let sql = ["select * from t where a = ? and b = ? and c = :c"];
        let slots = params::slots(&sql, &Driver::Sqlite);
        let typed = HashMap::from([
            (":c".to_string(), "3".to_string()),
            (slots[1].key.clone(), "2".to_string()),
        ]);
        let texts = |typed| -> Vec<String> {
            let rows = prefilled(slots.clone(), typed);
            rows.into_iter().map(|row| row.1).collect()
        };
        assert_eq!(texts(Some(&typed)), ["", "2", "3"]);
        assert_eq!(texts(None), ["", "", ""]);
    }
}
