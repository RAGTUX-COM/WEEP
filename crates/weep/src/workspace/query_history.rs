//! Query history in the workspace (the databases pack's revisit, step 11):
//! each statement a SQL file runs is kept for its connection
//! (`weep_db::history`, off the main thread), and `weep/database/history`
//! lists the active SQL file's connection's in the Goto frame
//! (`history_popup.rs`): Enter puts one into the file at the caret,
//! Ctrl+Enter runs it again.
//!
//! - **What is kept**: a statement a SQL file ran, or one the list ran
//!   again, with when it was sent, how long it took, what it gave (rows,
//!   changed rows, done, or the error's code) and the file. A table's rows
//!   asked for in the Database tool are not, nor a statement that was never
//!   sent (its connection closed first: the store's own error, after no
//!   time), nor one [`weep_db::history::secret`] finds a password, a key or
//!   a token could be in.
//! - **Where**: WEEP's config folder, `db-history/`, per workspace and
//!   connection, as the catalog's cache; never in the workspace.
//! - **Off**: `weep.database.queryHistory` false keeps nothing more; the
//!   list still shows what was kept.

use super::*;
use crate::database_store::ConnectionId;
use crate::history_popup::{HistoryEvent, HistoryPopup, HistoryRow};
use std::time::SystemTime;
use weep_db::history::{self, Limits, Query, Record};
use weep_db::Outcome;

/// The list that is up: the popup and the connection it is of.
pub(super) type HistoryList = Option<(Entity<HistoryPopup>, ConnectionId)>;

impl Workspace {
    /// Where a connection's history is kept: WEEP's config folder, and the
    /// folder its connection files are relative to (the cache's two).
    pub(super) fn history_place(
        &self,
        connection: &ConnectionId,
        cx: &App,
    ) -> Option<(PathBuf, PathBuf)> {
        let config = weep_settings::weep_config_dir()?;
        let root = self.databases.store.read(cx).files(connection.scope)?.root;
        Some((config, root))
    }

    /// Keeps a statement a SQL file ran (`console_ran`), off the main
    /// thread. `file`: the SQL file it came from.
    pub(super) fn record_query(
        &mut self,
        connection: &ConnectionId,
        sql: &str,
        file: Option<&Path>,
        result: &Result<Outcome, weep_db::Error>,
        took: Duration,
        cx: &mut Context<Self>,
    ) {
        let on = cx
            .global::<crate::settings::AppSettings>()
            .settings
            .weep_database_query_history();
        // Never sent: the store answers with its own words, after no time.
        let unsent = result.is_err() && took.is_zero();
        if !on || unsent {
            return;
        }
        let Some(info) = self.databases.store.read(cx).info(connection) else {
            return;
        };
        let Some((config, root)) = self.history_place(connection, cx) else {
            return;
        };
        let file = file.map(|file| history::file_name(&self.root, file));
        let record = Record::new(sql, result, took, SystemTime::now(), file, &info.name);
        let (key, driver) = (connection.key.clone(), info.driver);
        cx.background_spawn(async move {
            let now = SystemTime::now();
            if let Err(e) = history::record(
                &config,
                &root,
                &key,
                &driver,
                &record,
                Limits::default(),
                now,
            ) {
                eprintln!("weep: query history: {e}");
            }
        })
        .detach();
    }

    /// `weep/database/history`: the active SQL file's connection's
    /// statements, newest first.
    pub(super) fn database_history(
        &mut self,
        _: &DatabaseHistory,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(path) = self
            .active_editor()
            .and_then(|editor| editor.read(cx).path(cx))
            .filter(|path| console::is_sql(path))
        else {
            self.notify(
                Level::Info,
                "No SQL file",
                Some("Open a .sql file to see its connection's query history".into()),
                cx,
            );
            return;
        };
        let Some(info) = self.console_connection(&path, cx) else {
            self.notify(
                Level::Info,
                "No connection",
                Some("Choose the connection this SQL file runs on to see its query history".into()),
                cx,
            );
            return;
        };
        let Some((config, root)) = self.history_place(&info.id, cx) else {
            return;
        };
        let key = info.id.key.clone();
        cx.spawn(async move |this, cx| {
            let history = cx
                .background_spawn(async move { history::History::load(&config, &root, &key) })
                .await;
            let _ = this.update(cx, |this, cx| this.show_history(info, history, cx));
        })
        .detach();
    }

    fn show_history(
        &mut self,
        info: crate::database_store::ConnectionInfo,
        history: history::History,
        cx: &mut Context<Self>,
    ) {
        let now = SystemTime::now();
        let secs = now
            .duration_since(SystemTime::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs() as i64);
        let offset = i64::from(weep_history::local_offset(secs));
        let rows: Vec<HistoryRow> = history
            .recent(&Query::default())
            .into_iter()
            .map(|record| HistoryRow {
                sql: record.sql.clone(),
                right: history::row_words(record, now, offset),
                failed: record.outcome.failed(),
            })
            .collect();
        let title = format!("Query History: {}", info.name);
        let popup = cx.new(|cx| HistoryPopup::new(title, rows, cx));
        cx.subscribe(&popup, |this, popup, event: &HistoryEvent, cx| {
            if this.console.history.as_ref().map(|h| &h.0) != Some(&popup) {
                return;
            }
            let (_, connection) = this.console.history.take().expect("checked");
            this.focus_active_editor(cx);
            cx.notify();
            match event {
                HistoryEvent::Insert(sql) => this.insert_history(sql, cx),
                HistoryEvent::Run(sql) => this.run_history(&connection, sql, cx),
                HistoryEvent::Cancel => {}
            }
        })
        .detach();
        let handle = popup.read(cx).focus_handle(cx);
        self.console.history = Some((popup, info.id));
        self.focus_later(handle, cx);
        cx.notify();
    }

    /// Enter: the statement at the active SQL file's caret, ended with `;`
    /// so it stands apart from the next.
    fn insert_history(&mut self, sql: &str, cx: &mut Context<Self>) {
        let Some(editor) = self.active_editor().cloned() else {
            return;
        };
        if !editor
            .read(cx)
            .path(cx)
            .is_some_and(|path| console::is_sql(&path))
        {
            return;
        }
        let text = insertion(sql);
        editor.update(cx, |e, cx| e.paste_text(&text, cx));
    }

    /// Ctrl+Enter: the statement runs again on its connection, as a run of
    /// its own (no file's marks: it is not in one).
    fn run_history(&mut self, connection: &ConnectionId, sql: &str, cx: &mut Context<Self>) {
        let piece = console::Piece {
            sql: sql.to_string(),
            range: 0..sql.chars().count(),
        };
        // Its parameters are asked for again: the history has none.
        self.ask_then_run(connection.clone(), None, vec![piece], None, cx);
    }
}

/// What Enter puts in: the statement with a `;` after it where it has none.
pub fn insertion(sql: &str) -> String {
    let sql = sql.trim_end();
    if sql.ends_with(';') {
        sql.to_string()
    } else {
        format!("{sql};")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_statement_goes_in_with_its_end() {
        assert_eq!(insertion("select 1"), "select 1;");
        assert_eq!(insertion("select 1;\n"), "select 1;");
    }
}
