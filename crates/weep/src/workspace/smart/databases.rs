//! C and C++: Fleet's `lsp.clangd.compilation.databases`
//! (`weep_cmake::databases`) as clangd starts. One file is handed to it as
//! its folder. Several are joined into one in WEEP's cache first, on a
//! worker thread (a large project's file is large), and clangd starts when
//! that is done.

use super::*;
use weep_cmake::databases::{self, Need};

/// What was made of the key for a clangd's root.
enum Joined {
    /// Being joined; dropped, the answer is not used.
    Under(#[allow(dead_code)] Task<()>),
    /// The folder of the joined file; `None` where that failed (said), and
    /// clangd starts without it.
    Done(Option<PathBuf>),
}

/// The joined databases by clangd's root, until the servers start again.
#[derive(Default)]
pub(super) struct Databases(HashMap<PathBuf, Joined>);

impl Databases {
    /// The servers start again: the files are read again.
    pub(super) fn forget(&mut self) {
        self.0.clear();
    }
}

impl Workspace {
    /// Adds what the key says to the arguments `row`'s server is started
    /// with in `root`, unless the user's own name a folder. False: not yet,
    /// the files are being joined and the server starts after that.
    pub(super) fn databases_ready(
        &mut self,
        row: &'static weep_lang::Server,
        root: &Path,
        args: &mut Vec<String>,
        cx: &mut Context<Self>,
    ) -> bool {
        if row.id != "clangd" || crate::pack::names_compile_commands(args) {
            return true;
        }
        let files = databases::chosen(
            Self::settings(cx).values(),
            crate::settings::for_root(cx, &self.root).values(),
            &self.root,
        );
        let folder = match databases::need(&files) {
            Need::Nothing => {
                if !files.is_empty() {
                    eprintln!("weep: no file of {} is there: {files:?}", databases::KEY);
                }
                None
            }
            Need::Folder(folder) => Some(folder),
            Need::Merge(files) => match self.smart.databases.0.get(root) {
                Some(Joined::Under(_)) => return false,
                Some(Joined::Done(folder)) => folder.clone(),
                None => {
                    self.join_databases(root.to_path_buf(), files, cx);
                    return false;
                }
            },
        };
        if let Some(folder) = folder {
            args.push(crate::pack::compile_commands_argument(&folder));
        }
        true
    }

    fn join_databases(&mut self, root: PathBuf, files: Vec<PathBuf>, cx: &mut Context<Self>) {
        let cache = crate::workspace::tests::cache_dir()
            .unwrap_or_else(|| std::env::temp_dir().join("weep"));
        let into = databases::merged_folder(&cache, &root);
        let key = root.clone();
        let task = cx.spawn(async move |this, cx| {
            let result = cx
                .background_spawn(async move { databases::merge(&files, &into).map(|_| into) })
                .await;
            let _ = this.update(cx, |this, cx| {
                let folder = match result {
                    Ok(folder) => Some(folder),
                    Err(why) => {
                        this.notify_error("The compilation databases were not read", why, cx);
                        None
                    }
                };
                this.smart.databases.0.insert(key, Joined::Done(folder));
                if this.smart.enabled {
                    for doc in this.documents.clone() {
                        this.smart_document_opened(&doc, cx);
                    }
                    this.smart_refresh_editors(cx);
                }
                cx.notify();
            });
        });
        self.smart.databases.0.insert(root, Joined::Under(task));
    }
}
