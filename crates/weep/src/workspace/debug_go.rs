//! The Go pack (`docs/go.md`, rung 4): a missing Delve said with its install
//! line and a link that runs `go install github.com/go-delve/delve/cmd/dlv@latest`
//! into WEEP's own adapters folder (`adapters/dlv`, `GOBIN`), as a missing
//! gopls is (rule 4 of admission: the one fetch, on the click). The words
//! are estimates.

use super::*;

impl Workspace {
    /// Delve is not on this machine: what is missing, with the install link.
    pub(super) fn offer_delve(&mut self, cx: &mut Context<Self>) {
        if self.debug.installing.contains(weep_dap::DLV) {
            self.notify(Level::Info, "Installing Delve...".to_string(), None, cx);
            return;
        }
        let text = weep_dap::missing_adapter(weep_dap::DLV);
        let weak = cx.weak_entity();
        let install: crate::notifications::LinkFn = std::rc::Rc::new(move |_, cx| {
            let _ = weak.update(cx, |this, cx| this.install_delve(cx));
        });
        self.notifications.update(cx, |n, cx| {
            let link = ("Install into WEEP's folder".into(), install);
            // The install line and the folders looked in are read whole.
            let id = n.push_linked(Level::Error, "No debug adapter found", Some(text), link, cx);
            n.show_whole(id);
        });
    }

    /// The link's click: `go install` off the main thread. The user then
    /// debugs again.
    fn install_delve(&mut self, cx: &mut Context<Self>) {
        let Some(own) = crate::pack::adapters_dir() else {
            return;
        };
        if !self.debug.installing.insert(weep_dap::DLV) {
            return;
        }
        let root = self.root.clone();
        let line = weep_dap::go::install_line();
        self.notify(Level::Info, format!("Installing Delve: {line}"), None, cx);
        cx.spawn(async move |this, cx| {
            let done = cx
                .background_spawn(async move { weep_dap::go::install(&own, &root) })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.debug.installing.remove(weep_dap::DLV);
                match done {
                    Ok(program) => this.notify(
                        Level::Success,
                        format!("Installed Delve ({})", program.display()),
                        None,
                        cx,
                    ),
                    Err(e) => this.notify_error("Delve was not installed", e, cx),
                }
                cx.notify();
            });
        })
        .detach();
    }
}
