//! The revisit's step 12 in the workspace (`docs/databases.md`, decision
//! 12): the connection form as an editor tab (`connection_form.rs`), and
//! connections in and out of the files.
//!
//! - **The form** opens from the Database tool's `+`, a quick add of its
//!   empty state (a driver named), Edit on a connection's menu, and
//!   `weep/database/new-connection` and `weep/database/edit-connection`.
//!   One tab per connection: a second Edit shows the tab already open.
//! - **Rename** asks for the name in Fleet's confirm dialog with a field
//!   (the form of "Push to a New Remote Branch"), **Delete** asks first
//!   ("Delete" is the dangerous button): the row leaves its file with the
//!   user's part of it, and the store forgets its password (the keyring's
//!   too) when it reads the files again. A form open on it closes.
//! - **Copy** puts WEEP's JSON row on the clipboard (`weep_db::transfer`,
//!   which says why that format), **Paste** takes that row, several, a
//!   whole connections file or DataGrip's data source XML, into the pair of
//!   the selected row (the workspace's where none is selected). Ctrl+C and
//!   Ctrl+V in the tool (`database_tool.rs`).
//! - **Import from DataGrip** reads the workspace's own
//!   `.idea/dataSources.xml` (with its `.local` twin) where it has one, and
//!   otherwise asks for a project folder with the platform's folder picker
//!   (`weep_db::datagrip`). A data source imported before (its uuid is the
//!   connection's id) is not added again. No password is ever imported.
//!
//! What each did is said in a notification: what was added, what was left
//! out and why, and that a password found was not taken.

use super::*;
use crate::connection_form::{ConnectionForm, ConnectionFormEvent};
use crate::database_store::{ConnectionId, Scope};
use crate::database_tool::Verb;
use weep_db::{form, transfer, Driver};

pub(super) fn actions(d: Div, cx: &Context<Workspace>) -> Div {
    d.on_action(cx.listener(Workspace::database_new_connection))
        .on_action(cx.listener(Workspace::database_edit_connection))
        .on_action(cx.listener(Workspace::database_rename_connection))
        .on_action(cx.listener(Workspace::database_delete_connection))
        .on_action(cx.listener(Workspace::database_copy_connection))
        .on_action(cx.listener(Workspace::database_paste_connections))
        .on_action(cx.listener(Workspace::database_import_datagrip))
}

/// What a paste or an import says: its title and text, from what was added,
/// what was there already, what was left out and the passwords not taken.
pub fn added_words(
    what: &str,
    added: usize,
    already: &[String],
    skipped: &[(String, String)],
    notes: &[(String, String)],
    passwords: usize,
) -> (String, String) {
    let title = match added {
        0 => format!("{what}: no connection added"),
        1 => format!("{what}: 1 connection added"),
        n => format!("{what}: {n} connections added"),
    };
    let mut lines: Vec<String> = Vec::new();
    if !already.is_empty() {
        lines.push(format!("Already there: {}", already.join(", ")));
    }
    for (name, why) in skipped {
        lines.push(format!("Left out {name}: {why}"));
    }
    for (name, what) in notes {
        lines.push(format!("{name}: {what}"));
    }
    match passwords {
        0 => {}
        1 => lines.push(
            "A password was found and not taken: WEEP keeps passwords in the system's keyring"
                .to_string(),
        ),
        n => lines.push(format!(
            "{n} passwords were found and not taken: WEEP keeps passwords in the system's keyring"
        )),
    }
    (title, lines.join("\n"))
}

impl Workspace {
    /// The form's tabs, and whose each is.
    fn connection_forms(&self) -> Vec<(EntityId, Entity<ConnectionForm>)> {
        self.every_tab()
            .filter_map(|tab| match &tab.view {
                TabView::Connection(form) => Some((tab.id(), form.clone())),
                _ => None,
            })
            .collect()
    }

    /// Opens the connection form: for `editing`, the tab already open on
    /// it if there is one; else a new connection's of `driver`.
    pub(super) fn open_connection_form(
        &mut self,
        editing: Option<ConnectionId>,
        driver: Option<Driver>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(id) = &editing {
            let open = self
                .connection_forms()
                .into_iter()
                .find(|(_, form)| form.read(cx).editing() == Some(id))
                .map(|(tab, _)| tab);
            if let Some(tab) = open {
                if self.reveal_docked(tab, cx) {
                    return;
                }
                if let Some((p, ix)) = self.tab_place(tab) {
                    self.activate_tab(p, ix, window, cx);
                    return;
                }
            }
        }
        let store = self.databases.store.clone();
        let root = self.root.clone();
        let form = cx.new(|cx| ConnectionForm::new(store, root, editing, driver, cx));
        cx.subscribe(&form, |this, form, event: &ConnectionFormEvent, cx| {
            this.on_connection_form_event(form, event, cx)
        })
        .detach();
        let p = self.active_pane;
        let pane = &mut self.panes[p];
        pane.tabs.push(Tab {
            view: TabView::Connection(form.clone()),
            preview: false,
        });
        pane.active = Some(pane.tabs.len() - 1);
        pane.scroll.scroll_to_item(pane.tabs.len() - 1);
        self.after_activate(cx);
        let first = form.read(cx).first_field(cx);
        self.focus_later(first, cx);
        cx.notify();
    }

    fn on_connection_form_event(
        &mut self,
        form: Entity<ConnectionForm>,
        event: &ConnectionFormEvent,
        cx: &mut Context<Self>,
    ) {
        match event {
            // A first connections file makes the tools show (rule 4).
            ConnectionFormEvent::Saved(_) => {
                self.files_changed(cx);
                self.databases_indexed(cx);
                cx.notify();
            }
            ConnectionFormEvent::Invalid(handle) => self.focus_later(handle.clone(), cx),
            ConnectionFormEvent::Delete(id) => self.ask_delete_connection(id.clone(), cx),
            // Test Connection's questions are a connect's, through the same
            // dialogs (`workspace/databases.rs`).
            ConnectionFormEvent::SshSecret {
                name,
                keep,
                refused,
            } => self.ask_database_password(
                super::databases::Asker::Form(form.downgrade()),
                name,
                None,
                *keep,
                Some(refused.clone()),
                true,
                cx,
            ),
            ConnectionFormEvent::HostKey { name, message } => self.ask_ssh_host(
                super::databases::Asker::Form(form.downgrade()),
                name,
                message,
                cx,
            ),
        }
    }

    /// The name a connection's questions call it by.
    fn connection_name(&self, id: &ConnectionId, cx: &App) -> String {
        self.databases
            .store
            .read(cx)
            .connection(id)
            .map(crate::database_store::shown_name)
            .unwrap_or_else(|| id.key.clone())
    }

    /// Delete's question, then the row out of its file.
    pub(super) fn ask_delete_connection(&mut self, id: ConnectionId, cx: &mut Context<Self>) {
        let name = self.connection_name(&id, cx);
        let file = match id.scope {
            Scope::Workspace => "the workspace's connections file",
            Scope::User => "WEEP's connections file",
        };
        self.confirm(
            format!("Delete the connection {name}?"),
            Some(format!("It leaves {file}, with your part of it and its saved password.").into()),
            vec![
                DialogButton::dangerous("Delete"),
                DialogButton::secondary("Cancel"),
            ],
            cx,
            move |this, ix, cx| {
                if ix == 0 {
                    this.delete_connection(&id, cx);
                }
            },
        );
    }

    fn delete_connection(&mut self, id: &ConnectionId, cx: &mut Context<Self>) {
        let store = self.databases.store.clone();
        let Some(files) = store.read(cx).files(id.scope) else {
            return;
        };
        // An open connection closes first (what it has open rolls back, as
        // for any connection gone from its file).
        store.update(cx, |store, cx| store.disconnect(id, cx));
        match form::delete(&files, &id.key) {
            Ok(_) => {}
            Err(e) => {
                self.notify_error("Cannot delete the connection", e, cx);
                return;
            }
        }
        store.update(cx, |store, cx| store.reload_now(cx));
        // Its forms close.
        let open: Vec<EntityId> = self
            .connection_forms()
            .into_iter()
            .filter(|(_, form)| form.read(cx).editing() == Some(id))
            .map(|(tab, _)| tab)
            .collect();
        for tab in open {
            if let Some((p, ix)) = self.tab_place(tab) {
                self.remove_tab(p, ix, cx);
                self.after_activate(cx);
            } else {
                self.remove_docked(tab, cx);
            }
        }
        self.databases_indexed(cx);
        cx.notify();
    }

    /// Rename's question, the name in a field.
    pub(super) fn ask_rename_connection(&mut self, id: ConnectionId, cx: &mut Context<Self>) {
        let name = self.connection_name(&id, cx);
        self.confirm_with_field(
            format!("Rename the connection {name}"),
            "New name".into(),
            &name,
            vec![
                DialogButton::primary("Rename"),
                DialogButton::secondary("Cancel"),
            ],
            cx,
            move |this, ix, text, cx| {
                if ix == 0 {
                    this.rename_connection(&id, &text, cx);
                }
            },
        );
    }

    fn rename_connection(&mut self, id: &ConnectionId, name: &str, cx: &mut Context<Self>) {
        let store = self.databases.store.clone();
        let Some(files) = store.read(cx).files(id.scope) else {
            return;
        };
        match form::rename(&files, &id.key, name) {
            Ok(Some(key)) => {
                if key != id.key {
                    // Known by its name: the tool's selection and an open
                    // form follow the new one.
                    let new = ConnectionId {
                        scope: id.scope,
                        key,
                    };
                    for (_, form) in self.connection_forms() {
                        if form.read(cx).editing() == Some(id) {
                            let new = new.clone();
                            form.update(cx, |form, cx| form.set_editing(new, cx));
                        }
                    }
                }
                store.update(cx, |store, cx| store.reload_now(cx));
            }
            Ok(None) => {}
            Err(e) => self.notify_error("Cannot rename the connection", e, cx),
        }
    }

    /// Paste: the clipboard's connections into the pair of `scope`.
    pub(super) fn paste_connections(&mut self, scope: Scope, cx: &mut Context<Self>) {
        let text = cx
            .read_from_clipboard()
            .and_then(|item| item.text())
            .unwrap_or_default();
        let pasted = match transfer::paste(&text, &self.root) {
            Ok(pasted) => pasted,
            Err(e) => {
                self.notify(Level::Error, "Nothing to paste", Some(e), cx);
                return;
            }
        };
        let (rows, skipped, passwords) = (pasted.rows, pasted.skipped, pasted.passwords);
        self.add_connections("Paste", scope, rows, &skipped, &pasted.notes, passwords, cx);
    }

    /// Adds connections to a pair and says what was done.
    #[allow(clippy::too_many_arguments)]
    fn add_connections(
        &mut self,
        what: &str,
        scope: Scope,
        rows: Vec<(weep_db::Connection, weep_db::Local)>,
        skipped: &[(String, String)],
        notes: &[(String, String)],
        passwords: usize,
        cx: &mut Context<Self>,
    ) {
        let store = self.databases.store.clone();
        let Some(files) = store.read(cx).files(scope) else {
            return;
        };
        let added = if rows.is_empty() {
            form::Added::default()
        } else {
            match form::add_all(&files, rows) {
                Ok(added) => added,
                Err(e) => {
                    self.notify_error(&format!("{what}: the connections file"), e, cx);
                    return;
                }
            }
        };
        if !added.keys.is_empty() {
            store.update(cx, |store, cx| store.reload_now(cx));
            self.files_changed(cx);
            self.databases_indexed(cx);
        }
        let (title, text) = added_words(
            what,
            added.keys.len(),
            &added.already,
            skipped,
            notes,
            passwords,
        );
        let level = if added.keys.is_empty() {
            Level::Error
        } else {
            Level::Info
        };
        self.notify(level, title, (!text.is_empty()).then_some(text), cx);
    }

    /// Import from DataGrip: the workspace's own `.idea`, else a folder the
    /// user picks.
    pub(super) fn import_datagrip(&mut self, cx: &mut Context<Self>) {
        let own = self.root.join(".idea").join("dataSources.xml");
        if own.is_file() {
            let folder = self.root.clone();
            self.import_datagrip_from(&folder, cx);
            return;
        }
        let answer = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: None,
        });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = answer.await else {
                return;
            };
            let Some(folder) = paths.into_iter().next() else {
                return;
            };
            let _ = this.update(cx, |this, cx| this.import_datagrip_from(&folder, cx));
        })
        .detach();
    }

    fn import_datagrip_from(&mut self, folder: &Path, cx: &mut Context<Self>) {
        match weep_db::datagrip::read_folder(folder, &self.root) {
            Ok(imported) => {
                let (rows, skipped) = (imported.rows, imported.skipped);
                let what = "Import from DataGrip";
                self.add_connections(
                    what,
                    Scope::Workspace,
                    rows,
                    &skipped,
                    &imported.notes,
                    imported.passwords,
                    cx,
                );
            }
            Err(e) => self.notify(Level::Error, "Nothing to import", Some(e), cx),
        }
    }

    // ---- the actions ----------------------------------------------------

    fn database_new_connection(
        &mut self,
        _: &DatabaseNewConnection,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_connection_form(None, None, window, cx);
    }

    fn database_edit_connection(
        &mut self,
        _: &DatabaseEditConnection,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.database_verb(Verb::Edit, window, cx);
    }

    fn database_rename_connection(
        &mut self,
        _: &DatabaseRenameConnection,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.database_verb(Verb::Rename, window, cx);
    }

    fn database_delete_connection(
        &mut self,
        _: &DatabaseDeleteConnection,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.database_verb(Verb::Delete, window, cx);
    }

    fn database_copy_connection(
        &mut self,
        _: &DatabaseCopyConnection,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.database_verb(Verb::CopyConnection, window, cx);
    }

    fn database_paste_connections(
        &mut self,
        _: &DatabasePasteConnections,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.database_verb(Verb::Paste, window, cx);
    }

    fn database_import_datagrip(
        &mut self,
        _: &DatabaseImportDataGrip,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.database_verb(Verb::Import, window, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_paste_says_what_it_did() {
        assert_eq!(
            added_words("Paste", 2, &[], &[], &[], 0),
            ("Paste: 2 connections added".to_string(), String::new())
        );
        let (title, text) = added_words(
            "Import from DataGrip",
            0,
            &["shop".to_string()],
            &[(
                "legacy".to_string(),
                "WEEP has no driver for `oracle`".to_string(),
            )],
            &[(
                "shared".to_string(),
                "its SSH tunnel is a configuration of DataGrip's own folder, not imported"
                    .to_string(),
            )],
            1,
        );
        assert_eq!(title, "Import from DataGrip: no connection added");
        assert_eq!(
            text.lines().collect::<Vec<_>>(),
            [
                "Already there: shop",
                "Left out legacy: WEEP has no driver for `oracle`",
                "shared: its SSH tunnel is a configuration of DataGrip's own folder, not imported",
                "A password was found and not taken: WEEP keeps passwords in the system's keyring",
            ]
        );
    }
}
