//! The web pack's markup servers in the workspace (`docs/web/markup.md`):
//! what the HTML, CSS and JSON servers use of the protocol that the M7
//! surfaces did not have. None of it names a server: each is asked of
//! whichever server on a file says it answers.
//!
//! - **A schema's address** (`vscode/content`, [`Event::Content`]): the
//!   JSON server asks WEEP for what it does not read itself.
//!   `weep_lsp::schemas` decides: from WEEP's `schemas` folder, fetched off
//!   the main thread when `weep.json.schemaDownload.enable` is on, or
//!   refused. Nothing is fetched otherwise (rule 4 of admission).
//! - **Colours** (`textDocument/documentColor`): asked 250 ms after the
//!   last change, as the tokens are, and kept by the document as
//!   `annotations::ColourSwatch`es, which the editor underlines each in
//!   its own colour.
//! - **Links** (`textDocument/documentLink`): `go-to-declaration` on a
//!   place the server has no declaration for follows the link there, if
//!   there is one: a file opens in the editor, any other address is
//!   handed to the system (on that key only). Every server on the file
//!   that has links is asked (the style sheet's `@import` is the CSS
//!   server's, its `@config` Tailwind's); of two with a link there, the
//!   first in the row's order is followed (`weep_lsp::several`).

use super::*;
use crate::annotations::ColourSwatch;
use weep_lsp::color::DocumentColor;
use weep_lsp::links::{DocumentLinkRequest, Target};
use weep_lsp::lsp_types::request::DocumentLinkResolve;
use weep_lsp::schemas::{self, Answer};
use weep_lsp::several::{Turn, Turns};

/// The link at the caret as the servers asked for it answer, and where
/// the text was then.
struct FollowedLink {
    path: PathBuf,
    version: u64,
    /// The servers asked, in the row's order.
    servers: Vec<usize>,
    turns: Turns<Target>,
}

/// WEEP's folder for fetched schemas: `schemas` in its config folder.
fn schemas_dir() -> Option<PathBuf> {
    Some(weep_settings::weep_config_dir()?.join("schemas"))
}

/// The requests for colours still waiting, by file: only the last one of a
/// file is sent.
#[derive(Debug, Default)]
pub(super) struct ColourRequests {
    epoch: HashMap<PathBuf, u64>,
    /// The web pack's step 7: each server's colours for a file's text of
    /// a buffer version, laid together (the CSS server's and Tailwind's).
    found: HashMap<PathBuf, (u64, std::collections::BTreeMap<usize, Vec<ColourSwatch>>)>,
}

impl ColourRequests {
    pub(super) fn forget(&mut self, path: &Path) {
        self.epoch.remove(path);
        self.found.remove(path);
    }

    /// `server`'s colours for `version` of the file, and every server's
    /// for that version together, in the servers' order.
    fn land(
        &mut self,
        path: &Path,
        version: u64,
        server: usize,
        swatches: Vec<ColourSwatch>,
    ) -> Vec<ColourSwatch> {
        let entry = self
            .found
            .entry(path.to_path_buf())
            .or_insert_with(|| (version, Default::default()));
        if entry.0 != version {
            *entry = (version, Default::default());
        }
        entry.1.insert(server, swatches);
        entry.1.values().flatten().cloned().collect()
    }
}

impl Workspace {
    /// A server asked for the text at `uri` (a schema's address).
    pub(super) fn content_requested(
        &mut self,
        ix: usize,
        id: Value,
        uri: String,
        cx: &mut Context<Self>,
    ) {
        let cache = schemas_dir();
        let server = &mut self.smart.servers[ix];
        let decided = schemas::decide(
            &uri,
            server.client.config(),
            server.row.defaults,
            cache.as_deref(),
        );
        match decided {
            Answer::Text(text) => server.client.respond(id, Ok(Value::String(text))),
            Answer::Refused(why) => server.client.respond(id, Err(ResponseError::new(1, why))),
            Answer::Fetch => {
                let (row, root) = (server.row.id, server.root.clone());
                cx.spawn(async move |this, cx| {
                    let fetched = cx
                        .background_spawn(async move { schemas::fetch(&uri, cache.as_deref()) })
                        .await;
                    let _ = this.update(cx, |this, _| {
                        // The server that asked, if it still runs.
                        let asked =
                            |s: &&mut Server| !s.exited && s.row.id == row && s.root == root;
                        let Some(server) = this.smart.servers.iter_mut().find(asked) else {
                            return;
                        };
                        let answer = match fetched {
                            Ok(text) => Ok(Value::String(text)),
                            Err(why) => Err(ResponseError::new(1, why)),
                        };
                        server.client.respond(id, answer);
                    });
                })
                .detach();
            }
        }
    }

    /// Asks for the file's colours 250 ms after the last change, when a
    /// server on it finds colours at all.
    pub(super) fn request_colours(&mut self, path: &Path, cx: &mut Context<Self>) {
        if self.answering(path, method::<DocumentColor>()).is_none() {
            return;
        }
        let epoch = self
            .smart
            .colours
            .epoch
            .entry(path.to_path_buf())
            .or_insert(0);
        *epoch += 1;
        let epoch = *epoch;
        let path = path.to_path_buf();
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(250))
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.smart.colours.epoch.get(&path) == Some(&epoch) {
                    this.send_colours_request(&path, cx);
                }
            });
        })
        .detach();
    }

    fn send_colours_request(&mut self, path: &Path, cx: &mut Context<Self>) {
        // The web pack's step 7: every server that finds colours is asked.
        let servers: Vec<usize> = self
            .servers_on(path)
            .into_iter()
            .filter(|&ix| {
                let s = &self.smart.servers[ix];
                s.ready && !s.exited && s.client.provides(method::<DocumentColor>())
            })
            .collect();
        for ix in servers {
            self.send_colours_request_to(ix, path, cx);
        }
    }

    pub(super) fn send_colours_request_to(
        &mut self,
        ix: usize,
        path: &Path,
        _cx: &mut Context<Self>,
    ) {
        let Some(uri) = weep_lsp::uri(path) else {
            return;
        };
        let Some(synced) = self.smart.servers[ix].open.get(path) else {
            return;
        };
        let asked = synced.buffer_version;
        let path = path.to_path_buf();
        self.request::<DocumentColor>(ix, weep_lsp::color::params(uri), move |this, result, cx| {
            let Ok(answer) = result else {
                return;
            };
            // The text moved on: the next answer is on its way.
            let open = this.smart.servers.get(ix).and_then(|s| s.open.get(&path));
            if open.is_none_or(|synced| synced.buffer_version != asked) {
                return;
            }
            let enc = this.encoding_of(ix);
            let Some(doc) = this.document_at(&path, cx) else {
                return;
            };
            doc.update(cx, |doc, cx| {
                if doc.buffer.version() != asked {
                    return;
                }
                let swatches = weep_lsp::color::swatches(&answer)
                    .into_iter()
                    .map(|s| ColourSwatch {
                        range: received(&doc.buffer, s.range, enc),
                        rgba: s.rgba,
                    })
                    .filter(|s| !s.range.is_empty())
                    .collect();
                let all = this.smart.colours.land(&path, asked, ix, swatches);
                doc.set_colour_swatches(asked, all, cx);
            });
        });
    }

    /// `go-to-declaration` found none at `located`: the link there is
    /// followed, if a server on the file knows one. A server's link to a
    /// file that is not there is none (the CSS server's for
    /// `@import "tailwindcss"`).
    pub(super) fn follow_link(&mut self, located: &Located, cx: &mut Context<Self>) {
        let path = located.path.clone();
        let Some(uri) = weep_lsp::uri(&path) else {
            return;
        };
        let servers: Vec<usize> = self
            .servers_on(&path)
            .into_iter()
            .filter(|&ix| {
                let s = &self.smart.servers[ix];
                s.ready && !s.exited && s.client.provides(method::<DocumentLinkRequest>())
            })
            .collect();
        let Some(doc) = self.document_at(&path, cx) else {
            return;
        };
        let doc = doc.read(cx);
        if servers.is_empty() || doc.buffer.version() != located.version {
            return;
        }
        // The place in each server's own columns.
        let at = lsp::Range::new(located.position, located.position);
        let offset = received(&doc.buffer, at, self.encoding_of(located.server)).start;
        let positions: Vec<lsp::Position> = servers
            .iter()
            .map(|&ix| sent(&doc.buffer, offset, self.encoding_of(ix)))
            .collect();
        let link = Rc::new(RefCell::new(FollowedLink {
            path,
            version: located.version,
            servers: servers.clone(),
            turns: Turns::new(servers.len()),
        }));
        if servers.len() > 1 {
            // One that says nothing holds the others back no longer.
            let link = link.clone();
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(CODE_ACTIONS_WAIT).await;
                let first = link.borrow_mut().turns.overdue();
                if let Some((place, target)) = first {
                    let _ = this.update(cx, |this, cx| {
                        this.follow_target(&link.borrow(), place, target, cx)
                    });
                }
            })
            .detach();
        }
        for (place, (ix, position)) in servers.into_iter().zip(positions).enumerate() {
            let link = link.clone();
            let params = weep_lsp::links::params(uri.clone());
            self.request::<DocumentLinkRequest>(ix, params, move |this, result, cx| {
                let answer = result.unwrap_or_default();
                let links = weep_lsp::links::links(&answer);
                if let Some(found) = weep_lsp::links::link_at(&links, position) {
                    this.link_answered(&link, place, Some(found.target.clone()), cx);
                    return;
                }
                // One without a target is its server's to resolve.
                let resolves = this.running(ix).is_some_and(|ix| {
                    let client = &this.smart.servers[ix].client;
                    client.provides(method::<DocumentLinkResolve>())
                });
                let unresolved = weep_lsp::links::unresolved_at(&answer, position);
                let Some(unresolved) = unresolved.filter(|_| resolves) else {
                    this.link_answered(&link, place, None, cx);
                    return;
                };
                this.request::<DocumentLinkResolve>(ix, unresolved, move |this, result, cx| {
                    let answer = Value::Array(vec![result.unwrap_or_default()]);
                    let links = weep_lsp::links::links(&answer);
                    let target = links.into_iter().next().map(|l| l.target);
                    this.link_answered(&link, place, target, cx);
                });
            });
        }
    }

    /// The server at `place` answered with the link's target, or that it
    /// has none there.
    fn link_answered(
        &mut self,
        link: &Rc<RefCell<FollowedLink>>,
        place: usize,
        target: Option<Target>,
        cx: &mut Context<Self>,
    ) {
        let target = target.filter(|t| match t {
            Target::File(file, _) => file.is_file(),
            Target::Address(address) => opens_outside(address),
        });
        let turn = link.borrow_mut().turns.answer(place, target);
        if let Turn::Taken(place, target) = turn {
            self.follow_target(&link.borrow(), place, target, cx);
        }
    }

    /// Opens `target`, unless the text has changed since or its editor is
    /// no longer the active one.
    fn follow_target(
        &mut self,
        link: &FollowedLink,
        place: usize,
        target: Target,
        cx: &mut Context<Self>,
    ) {
        let shown = self
            .active_editor()
            .is_some_and(|e| e.read(cx).path(cx).as_ref() == Some(&link.path));
        let same = self
            .document_at(&link.path, cx)
            .is_some_and(|d| d.read(cx).buffer.version() == link.version);
        if !shown || !same {
            return;
        }
        match target {
            Target::File(file, at) => {
                let (line, character) = at.unwrap_or_default();
                let at = lsp::Position::new(line, character);
                let enc = self.encoding_of(link.servers[place]);
                let (range, _) = self.target_range(&file, lsp::Range::new(at, at), enc, cx);
                self.record_history(cx);
                self.goto_position(file, range, cx);
            }
            Target::Address(address) => cx.open_url(&address),
        }
    }
}

/// Whether an address is handed to the system: the web's and mail's, never
/// a program's or a file's of another scheme.
fn opens_outside(address: &str) -> bool {
    ["https://", "http://", "mailto:"]
        .iter()
        .any(|scheme| address.starts_with(scheme))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_web_and_mail_addresses_leave_weep() {
        assert!(opens_outside("https://example.org/a.css"));
        assert!(opens_outside("http://example.org"));
        assert!(opens_outside("mailto:a@example.org"));
        for address in [
            "file:///etc/passwd",
            "javascript:alert(1)",
            "vscode://x",
            "data:text/html,x",
            "",
        ] {
            assert!(!opens_outside(address), "{address}");
        }
    }
}
