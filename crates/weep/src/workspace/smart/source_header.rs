//! C and C++ (`docs/c-cpp.md`): `weep/switch-source-header` opens the
//! header of the source file in the active editor, or the source of the
//! header, as the file's server answers clangd's
//! `textDocument/switchSourceHeader` (`weep_lsp::clangd`). Fleet has no
//! id for it. Asked of the file's first server, since clangd does not say
//! it in its capabilities; offered in Goto and answering from the keymap
//! only where a language present has that server
//! (`pack::SERVER_ACTIONS`), and needing Smart Mode like every server's
//! request.

use super::*;
use weep_lsp::clangd::{self, SwitchSourceHeader as SwitchRequest};

/// The action on the workspace's root.
pub(in crate::workspace) fn actions(d: Div, cx: &Context<Workspace>) -> Div {
    d.on_action(cx.listener(Workspace::switch_source_header))
}

/// The notification's title (WEEP's own words, an estimate).
const TITLE: &str = "Switch Header/Source";

impl Workspace {
    fn switch_source_header(
        &mut self,
        _: &SwitchSourceHeader,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let id = "weep/switch-source-header";
        if self.present.hidden_actions().contains(&id) {
            cx.propagate();
            return;
        }
        let Some(path) = self.active_editor().and_then(|e| e.read(cx).path(cx)) else {
            return;
        };
        let Some(server) = self.serving(&path, <SwitchRequest as lsp::request::Request>::METHOD)
        else {
            let message = Some("Turn on Smart Mode with clangd to switch".to_string());
            self.notify(Level::Info, TITLE, message, cx);
            return;
        };
        let Some(uri) = weep_lsp::uri(&path) else {
            return;
        };
        self.request::<SwitchRequest>(
            server,
            lsp::TextDocumentIdentifier { uri },
            move |this, result, cx| match result.ok().as_ref().and_then(clangd::counterpart) {
                Some(found) => {
                    this.record_history(cx);
                    this.open_path(found, false, cx);
                }
                None => {
                    let name = path.file_name().unwrap_or_default().to_string_lossy();
                    let message = Some(format!("No header or source file found for {name}"));
                    this.notify(Level::Info, TITLE, message, cx);
                }
            },
        );
    }
}
