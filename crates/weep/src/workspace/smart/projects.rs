//! The C# and F# pack's rung 1, no language named: what a server that
//! finds no project by itself is told to load (`weep_lsp::projects`;
//! roslyn-ls' `solution/open` and `project/open`), once it is ready and
//! again when the workspace's index shows other projects; and the lines of
//! a server's log its row says to the user (`Server::logged`: roslyn-ls'
//! word that a project is not restored), each once a session.

use super::*;

impl Workspace {
    /// Tells the server at `ix` what to load from the workspace's index,
    /// when its program takes it (`Program::open_projects`) and what it
    /// would be told differs from what it was told.
    pub(super) fn open_projects(&mut self, ix: usize) {
        let Some(server) = self.smart.servers.get(ix) else {
            return;
        };
        let Some(open) = server.opens.filter(|_| server.ready && !server.exited) else {
            return;
        };
        let index = &self.file_index;
        let files = index.entries().iter().map(|rel| index.absolute(rel));
        let Some((method, params)) = weep_lsp::projects::opening(open, &server.root, files) else {
            return;
        };
        let told = (method, params);
        if server.opened.as_ref() == Some(&told) {
            return;
        }
        let server = &mut self.smart.servers[ix];
        server.client.notify_raw(told.0, told.1.clone());
        server.opened = Some(told);
    }

    /// The workspace's index was read again: every server that is told
    /// its projects hears of new ones.
    pub(in crate::workspace) fn projects_indexed(&mut self) {
        for ix in 0..self.smart.servers.len() {
            self.open_projects(ix);
        }
    }

    /// A line of the server's log, said to the user when its row says so,
    /// once a session for each of the row's entries.
    pub(super) fn server_logged(&mut self, ix: usize, line: &str, cx: &mut Context<Self>) {
        let server = &self.smart.servers[ix];
        let (row, root) = (server.row, server.root.clone());
        if row.logged.is_empty() {
            return;
        }
        let Some((entry, says)) = weep_lsp::servers::logged(row, line, &root) else {
            return;
        };
        if !self.smart.logged.insert((row.id, entry.starts)) {
            return;
        }
        let name = server.client.name().to_string();
        self.notify(Level::Warning, name, Some(says), cx);
    }
}
