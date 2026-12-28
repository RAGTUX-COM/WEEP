//! The open files' inlay hints: asked for when a server of theirs is ready,
//! when it says so, after each edit, and when `editor.showInlayHints` goes
//! on. Every server on a file that has hints is asked, each on its own: its
//! answer takes the place of its last one alone (`Document::
//! set_inlay_hints_from` lays the servers' lists together in the row's
//! order), its refresh asks it alone, and it leaves with its own.
//! While it is off nothing is asked for and no answer is taken; the views
//! read the setting too, so it hides them at once.

use super::*;
use weep_lsp::inlay;
use weep_lsp::lsp_types::request::InlayHintRequest;

/// A file's requests to one server: the last one put off, the last one sent
/// and the newest one answered.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Order {
    waiting: u64,
    sent: u64,
    answered: u64,
}

/// Which request of each file is the one to send, and which answers are
/// too old. The numbers are never used again, so a file closed and opened
/// again does not take an answer meant for it before.
#[derive(Debug, Default)]
pub(super) struct InlayRequests {
    /// By the file and the server's index.
    files: HashMap<(PathBuf, usize), Order>,
    last: u64,
    /// `editor.showInlayHints`.
    on: bool,
}

impl InlayRequests {
    /// Whether the setting changed. Off, the requests put off are not
    /// sent, and those sent are not answered, not even when it is on again.
    fn switch(&mut self, on: bool) -> bool {
        if self.on == on {
            return false;
        }
        self.on = on;
        self.files.clear();
        true
    }

    /// The file's requests to the server at `ix`; one new here takes no
    /// answer to an earlier request.
    fn order(&mut self, path: &Path, ix: usize) -> &mut Order {
        let answered = self.last;
        let new = Order {
            answered,
            ..Default::default()
        };
        self.files.entry((path.to_path_buf(), ix)).or_insert(new)
    }

    /// Another request is put off, unless the hints are off; only the last
    /// one is sent.
    fn wait(&mut self, path: &Path, ix: usize) -> Option<u64> {
        if !self.on {
            return None;
        }
        let number = self.last + 1;
        self.order(path, ix).waiting = number;
        self.last = number;
        Some(number)
    }

    fn get(&self, path: &Path, ix: usize) -> Option<&Order> {
        self.files.get(&(path.to_path_buf(), ix))
    }

    fn is_last(&self, path: &Path, ix: usize, number: u64) -> bool {
        self.get(path, ix).is_some_and(|o| o.waiting == number)
    }

    /// The number of the request being sent.
    fn send(&mut self, path: &Path, ix: usize) -> u64 {
        let number = self.last + 1;
        self.order(path, ix).sent = number;
        self.last = number;
        number
    }

    /// Whether the answer to request `number` is newer than those so far.
    fn answer(&mut self, path: &Path, ix: usize, number: u64) -> bool {
        match self.files.get_mut(&(path.to_path_buf(), ix)) {
            Some(order) if number > order.answered && number <= order.sent => {
                order.answered = number;
                true
            }
            _ => false,
        }
    }

    /// Whether request `number`'s answer is still the newest one taken
    /// (none came after it while it was read).
    fn still_answered(&self, path: &Path, ix: usize, number: u64) -> bool {
        self.get(path, ix).is_some_and(|o| o.answered == number)
    }

    pub(super) fn forget(&mut self, path: &Path) {
        self.files.retain(|(file, _), _| file != path);
    }

    /// The server at `ix` is gone: none of its answers counts any more.
    pub(super) fn forget_server(&mut self, ix: usize) {
        self.files.retain(|(_, server), _| *server != ix);
    }

    /// Every server is: their indexes are the next ones'.
    pub(super) fn forget_servers(&mut self) {
        self.files.clear();
    }
}

impl Workspace {
    /// Follows `editor.showInlayHints` from now on.
    pub(in crate::workspace) fn watch_inlay_hints(&mut self, cx: &mut Context<Self>) {
        self.inlay_setting_changed(cx);
        cx.observe_global::<AppSettings>(Self::inlay_setting_changed)
            .detach();
        // M9: the servers' configuration follows the settings too, and the
        // gutter marks their own switch.
        self.watch_server_config(cx);
        self.watch_gutter_marks(cx);
    }

    /// The settings were read: on, the open files' hints are asked for;
    /// off, the ones there are go.
    fn inlay_setting_changed(&mut self, cx: &mut Context<Self>) {
        let on = Self::settings(cx).editor_show_inlay_hints();
        if !self.smart.inlay.switch(on) {
            return;
        }
        if on {
            let servers = self.smart.servers.iter().enumerate();
            let open: Vec<(usize, PathBuf)> = servers
                .flat_map(|(ix, s)| s.open.keys().map(move |path| (ix, path.clone())))
                .collect();
            for (ix, path) in open {
                self.request_inlay_hints_from(ix, &path, cx);
            }
        } else {
            for doc in &self.documents {
                doc.update(cx, |d, cx| d.clear_inlay_hints(cx));
            }
        }
    }

    /// Asks for the file's inlay hints 250 ms after the last change, as for
    /// the semantic tokens and the code lenses: each server on it.
    pub(super) fn request_inlay_hints(&mut self, path: &Path, cx: &mut Context<Self>) {
        for ix in self.servers_on(path) {
            self.request_inlay_hints_from(ix, path, cx);
        }
    }

    /// The same of the server at `ix` alone.
    pub(super) fn request_inlay_hints_from(
        &mut self,
        ix: usize,
        path: &Path,
        cx: &mut Context<Self>,
    ) {
        let Some(number) = self.smart.inlay.wait(path, ix) else {
            return;
        };
        let path = path.to_path_buf();
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(250))
                .await;
            let _ = this.update(cx, |this, _| {
                if this.smart.inlay.is_last(&path, ix, number) {
                    this.send_inlay_request(ix, &path);
                }
            });
        })
        .detach();
    }

    /// `textDocument/inlayHint` for the whole file, when the server at `ix`
    /// is ready and has hints.
    fn send_inlay_request(&mut self, ix: usize, path: &Path) {
        let Some(server) = self.running(ix).map(|ix| &self.smart.servers[ix]) else {
            return;
        };
        if !server.ready || !server.client.capabilities().is_some_and(inlay::provided) {
            return;
        }
        let (Some(uri), Some(synced)) = (weep_lsp::uri(path), server.open.get(path)) else {
            return;
        };
        let buffer_version = synced.buffer_version;
        let range = inlay::whole(&LineIndex::new(&synced.text), server.client.encoding());
        let number = self.smart.inlay.send(path, ix);
        let path = path.to_path_buf();
        self.request::<InlayHintRequest>(
            ix,
            lsp::InlayHintParams {
                work_done_progress_params: no_progress(),
                text_document: lsp::TextDocumentIdentifier { uri },
                range,
            },
            move |this, result, cx| match result {
                Ok(value) => this.set_inlay_hints(ix, &path, buffer_version, number, value, cx),
                // Asked while the server was still loading: again.
                Err(e) if is_retry(&e) && this.smart.inlay.answer(&path, ix, number) => {
                    this.request_inlay_hints_from(ix, &path, cx)
                }
                Err(_) => {}
            },
        );
    }

    /// The answer as the server's hints in the document, when the text is
    /// still the one it was asked about (else the next answer will do) and
    /// no newer answer of its came before it.
    fn set_inlay_hints(
        &mut self,
        ix: usize,
        path: &Path,
        buffer_version: u64,
        number: u64,
        answer: Value,
        cx: &mut Context<Self>,
    ) {
        let Some(server) = self.running(ix).map(|ix| &self.smart.servers[ix]) else {
            return;
        };
        let source = server.row.id;
        let Some(synced) = server.open.get(path) else {
            return;
        };
        if synced.buffer_version != buffer_version || !self.smart.inlay.answer(path, ix, number) {
            return;
        }
        // Read and mapped onto the text off the main thread (12 ms there in
        // a long file); kept only if no newer answer was taken meanwhile.
        let text = synced.text.clone();
        let encoding = server.client.encoding();
        let work = cx.background_spawn(async move {
            let answer = serde_json::from_value::<Option<Vec<lsp::InlayHint>>>(answer).ok()?;
            let index = LineIndex::new(&text);
            Some(inlay::hints(answer.unwrap_or_default(), &index, encoding))
        });
        let path = path.to_path_buf();
        cx.spawn(async move |this, cx| {
            let Some(hints) = work.await else { return };
            let _ = this.update(cx, |this, cx| {
                if !this.smart.inlay.still_answered(&path, ix, number) {
                    return;
                }
                // Where it stands among the servers on the file.
                let place = this.servers_on(&path).iter().position(|&on| on == ix);
                if let (Some(place), Some(doc)) = (place, this.document_at(&path, cx)) {
                    doc.update(cx, |d, cx| {
                        d.set_inlay_hints_from(source, place, buffer_version, hints, cx)
                    });
                }
            });
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn on() -> InlayRequests {
        let mut requests = InlayRequests::default();
        assert!(requests.switch(true));
        requests
    }

    #[test]
    fn nothing_is_asked_for_or_answered_while_off() {
        let path = Path::new("a.rs");
        let mut requests = InlayRequests::default();
        assert!(!requests.switch(false), "off at first");
        assert_eq!(requests.wait(path, 0), None);
        assert!(requests.switch(true));
        assert!(!requests.switch(true), "only a change counts");
        // One put off and one sent when it goes off.
        let waiting = requests.wait(path, 0).unwrap();
        let sent = requests.send(path, 0);
        assert!(requests.switch(false));
        assert!(!requests.is_last(path, 0, waiting));
        assert!(!requests.answer(path, 0, sent));
        assert_eq!(requests.wait(path, 0), None);
        // On again, the old ones still count for nothing.
        assert!(requests.switch(true));
        let next = requests.wait(path, 0).unwrap();
        assert!(!requests.is_last(path, 0, waiting));
        assert!(requests.is_last(path, 0, next));
        let resent = requests.send(path, 0);
        assert!(!requests.answer(path, 0, sent));
        assert!(requests.answer(path, 0, resent));
    }

    #[test]
    fn only_the_last_request_put_off_is_sent() {
        let mut requests = on();
        let (a, b) = (Path::new("a.rs"), Path::new("b.rs"));
        let first = requests.wait(a, 0).unwrap();
        let second = requests.wait(a, 0).unwrap();
        let other = requests.wait(b, 0).unwrap();
        assert!(!requests.is_last(a, 0, first));
        assert!(requests.is_last(a, 0, second));
        assert!(requests.is_last(b, 0, other));
    }

    #[test]
    fn an_older_answer_never_follows_a_newer_one() {
        let mut requests = on();
        let path = Path::new("a.rs");
        let first = requests.send(path, 0);
        let second = requests.send(path, 0);
        assert!(requests.answer(path, 0, second));
        assert!(!requests.answer(path, 0, first));
        assert!(!requests.answer(path, 0, second));
        let third = requests.send(path, 0);
        assert!(requests.answer(path, 0, third));
    }

    #[test]
    fn a_closed_files_requests_are_not_its_next_ones() {
        let mut requests = on();
        let path = Path::new("a.rs");
        let waiting = requests.wait(path, 0).unwrap();
        let sent = requests.send(path, 0);
        requests.forget(path);
        assert!(!requests.is_last(path, 0, waiting));
        assert!(!requests.answer(path, 0, sent));
        // Opened again.
        let next = requests.wait(path, 0).unwrap();
        assert_ne!(next, waiting);
        assert!(!requests.is_last(path, 0, waiting));
        let resent = requests.send(path, 0);
        assert!(!requests.answer(path, 0, sent));
        assert!(requests.answer(path, 0, resent));
    }

    #[test]
    fn two_servers_requests_of_one_file_are_their_own() {
        let mut requests = on();
        let path = Path::new("a.vue");
        // An edit asks both; the refresh of one puts off its own alone.
        let types = requests.wait(path, 0).unwrap();
        let markup = requests.wait(path, 1).unwrap();
        assert!(requests.is_last(path, 0, types) && requests.is_last(path, 1, markup));
        let again = requests.wait(path, 1).unwrap();
        assert!(requests.is_last(path, 0, types) && requests.is_last(path, 1, again));
        // The later request's answer comes first: the earlier one's, of the
        // other server, still counts.
        let types = requests.send(path, 0);
        let markup = requests.send(path, 1);
        assert!(requests.answer(path, 1, markup));
        assert!(requests.answer(path, 0, types));
        assert!(requests.still_answered(path, 1, markup));
        // A server gone takes its own requests along.
        let (types, markup) = (requests.send(path, 0), requests.send(path, 1));
        requests.forget_server(1);
        assert!(!requests.answer(path, 1, markup));
        assert!(requests.answer(path, 0, types));
        let types = requests.send(path, 0);
        requests.forget_servers();
        assert!(!requests.answer(path, 0, types));
    }
}
