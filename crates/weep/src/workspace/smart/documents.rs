//! The C# and F# pack's rung 1, no language named: the places a server
//! answers that are no files of the user's (`weep_lsp::documents`). A
//! document of the server's own scheme (csharp-ls' `csharp:` decompiled
//! types, roslyn-ls' `roslyn-source-generated:` sources) has its text asked
//! by the request its row names, kept in WEEP's cache folder
//! (`server-documents/<row>/...`) as a read-only file, and opened there; a
//! file the server wrote into its temporary folder (roslyn-ls' decompiled
//! types) is opened where it is, its document read-only.

use super::*;

/// WEEP's folder for the documents servers hand out, in its cache.
fn documents_dir() -> Option<PathBuf> {
    Some(super::super::tests::cache_dir()?.join("server-documents"))
}

impl Workspace {
    /// Opens `targets` of the server at `ix` as [`Workspace::open_targets`]
    /// does, once each document of the server's own scheme is kept as a
    /// file; one whose text does not come is left out.
    pub(super) fn open_server_targets(
        &mut self,
        ix: usize,
        title: &'static str,
        mut targets: Vec<(lsp::Uri, lsp::Range)>,
        enc: Encoding,
        cx: &mut Context<Self>,
    ) {
        let Some(server) = self.smart.servers.get(ix) else {
            return;
        };
        let (row, root, temp) = (server.row, server.root.clone(), server.temp.clone());
        let pending = targets.iter().find_map(|(uri, _)| {
            let documents = weep_lsp::documents::of(row.documents, uri.as_str())?;
            Some((uri.clone(), documents))
        });
        let Some((uri, documents)) = pending else {
            // Every target a file now: those the server wrote are read-only.
            for (uri, _) in &targets {
                let Some(path) = weep_lsp::path(uri) else {
                    continue;
                };
                if weep_lsp::documents::handed_out(&path, &root, &temp) {
                    self.smart.handed_out.insert(path);
                }
            }
            self.open_targets(title, targets, enc, cx);
            return;
        };
        let asked = uri.clone();
        let params = weep_lsp::documents::params(documents, uri.as_str());
        let id = self.smart.servers[ix]
            .client
            .request_raw(documents.request, params);
        let reply = move |this: &mut Workspace,
                          result: Result<Value, ResponseError>,
                          cx: &mut Context<Workspace>| {
            let kept = result
                .ok()
                .and_then(|answer| weep_lsp::documents::text(documents, &answer))
                .and_then(|text| {
                    let path =
                        weep_lsp::documents::cache_path(&documents_dir()?, row.id, asked.as_str());
                    weep_lsp::documents::keep(&path, &text).ok()?;
                    Some(path)
                });
            let file = kept.as_deref().and_then(weep_lsp::uri);
            match &file {
                Some(file) => {
                    for (uri, _) in targets.iter_mut().filter(|(u, _)| *u == asked) {
                        *uri = file.clone();
                    }
                    if let Some(path) = kept {
                        this.smart.handed_out.insert(path);
                    }
                }
                None => targets.retain(|(u, _)| *u != asked),
            }
            this.open_server_targets(ix, title, targets, enc, cx);
        };
        let pending = Pending::new(documents.request, &Value::Null, Box::new(reply));
        self.smart.servers[ix].pending.insert(id, pending);
    }
}
