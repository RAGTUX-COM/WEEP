//! Fleet's forms for three Git surfaces (M10, the git-forms lane; the M10
//! git pass in `docs/fleet-probe.md`):
//!
//! - **The History tool's chips** (history-01..04): each opens a filter
//!   menu (`ContextMenu::with_filter`) hung under it. The branch chip's
//!   field reads "Branch" over the local and remote branches, a ref at
//!   HEAD's commit written `* main` (`weep_git::HistoryRef`); the path
//!   chip's "Path" over a "Recent" section of the scopes chosen before
//!   (`hunks (git root)` first), typing searching the tracked files; the
//!   author chip's "Author" over "all users", "me" (`user.name`) and each
//!   author listed.
//! - **The main menu's Git rows** (menu-01, -02; the rows themselves in
//!   `main_menu.rs`): Commit..., Sync, Push, Pull, Fetch / Show History, New
//!   Branch..., Branches... / Current File › (File History, Toggle Git
//!   Blame, Compare with Branch..., Compare with Commit...) / Create Git
//!   Repository..., Clone.... Sync, Push, Pull and Fetch are grey without a
//!   remote, Push also with nothing to push, Toggle Git Blame without an
//!   editor focused and "Create Git Repository..." inside a repository, as
//!   in Fleet (the menu lanes' probe, 2026-12-18). Current File comparisons
//!   use the open document (`git_compare.rs`). Clone... is not implemented.
//! - `git/fetch`, `git/pull-and-push` (Sync) and `git/init` ("Create Git
//!   Repository...", `git init` in the workspace's folder), plain git
//!   through `weep-git`.

use super::*;
use crate::actions::{GitFetch, GitInit, GitPullAndPush};
use crate::git_tool::{AuthorFilter, HistoryChip};
use crate::menu::{ContextMenu, MenuEntry, MenuEvent, MenuSearch};

const PATH_RESULTS: usize = 50;

impl Workspace {
    /// What the main menu's Git rows grey by (`main_menu::git`): the
    /// repository, something to push, a remote.
    pub(super) fn main_git_state(&self, cx: &App) -> crate::main_menu::GitState {
        let tool = self.git_tool.read(cx);
        crate::main_menu::GitState {
            repo: self.repo.is_some(),
            comparable_file: self.comparison_file(cx).is_some(),
            can_push: tool.can_push(),
            remote: !tool.remotes().is_empty(),
        }
    }

    /// `git/fetch`: every remote, git's report in a notification.
    pub(super) fn git_fetch(&mut self, _: &GitFetch, _: &mut Window, cx: &mut Context<Self>) {
        self.run_git("Fetch", |repo| repo.fetch_report(), cx);
    }

    /// `git/pull-and-push` (the menu's Sync): a pull, then a push.
    pub(super) fn git_pull_and_push(
        &mut self,
        _: &GitPullAndPush,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.pull_current(true, cx);
    }

    /// `git/init` ("Create Git Repository..."): `git init` in the
    /// workspace's folder, then every Git view reads the new repository.
    pub(super) fn git_init(&mut self, _: &GitInit, _: &mut Window, cx: &mut Context<Self>) {
        if self.repo.is_some() {
            return;
        }
        let root = self.root.clone();
        cx.spawn(async move |this, cx| {
            let made = cx
                .background_spawn(async move {
                    weep_git::Repo::init(&root).map_err(|e| format!("{e:#}"))
                })
                .await;
            let _ = this.update(cx, |this, cx| match made {
                Ok(repo) => {
                    this.repo = Some(repo.clone());
                    let tool_repo = Some(repo.clone());
                    this.git_tool.update(cx, |t, cx| t.set_repo(tool_repo, cx));
                    this.history_tool
                        .update(cx, |t, cx| t.set_repo(Some(repo), cx));
                    this.refresh_git(cx);
                    this.files_changed(cx);
                }
                Err(e) => this.notify_error("Create Git Repository failed", e, cx),
            });
        })
        .detach();
    }

    pub(super) fn show_history_chip(
        &mut self,
        which: HistoryChip,
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(repo) = self.repo.clone() else {
            return;
        };
        let placeholder = match which {
            HistoryChip::Branch => "Branch",
            HistoryChip::Scope => "Path",
            HistoryChip::Author => "Author",
        };
        let menu = cx.new(|cx| {
            ContextMenu::loading("Loading…", at, cx).with_filter(placeholder, window, cx)
        });
        self.history_tool
            .update(cx, |t, cx| t.set_open_chip(Some(which), cx));
        cx.subscribe(&menu, |this, menu, _: &MenuEvent, cx| {
            if this.menu.as_ref() == Some(&menu) {
                this.history_tool
                    .update(cx, |t, cx| t.set_open_chip(None, cx));
            }
        })
        .detach();
        cx.observe_release(&menu, |this, _, cx| {
            // The old menu can be released after the next chip opens.
            if !this
                .menu
                .as_ref()
                .is_some_and(|m| m.read(cx).boxed_filter())
            {
                this.history_tool
                    .update(cx, |t, cx| t.set_open_chip(None, cx));
            }
        })
        .detach();
        let id = menu.entity_id();
        self.show_menu(menu, cx);
        let branch = self
            .history_tool
            .read(cx)
            .chosen_branch()
            .map(str::to_owned);
        cx.spawn(async move |this, cx| {
            let (root, branch, loaded) = cx
                .background_spawn(async move {
                    let loaded = ChipRows::load(&repo, which, branch.as_deref());
                    (repo.root, branch, loaded)
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                let Some(menu) = this.menu.as_ref().filter(|m| m.entity_id() == id) else {
                    return;
                };
                let result = if this.repo.as_ref().is_none_or(|repo| repo.root != root) {
                    Err("Repository changed")
                } else if which == HistoryChip::Scope
                    && this.history_tool.read(cx).chosen_branch() != branch.as_deref()
                {
                    Err("Branch changed")
                } else {
                    loaded.map(|rows| rows.entries(root, &this.history_tool, cx))
                };
                menu.update(cx, |menu, cx| match result {
                    Ok((entries, search)) => menu.finish_filter_loading(entries, search, cx),
                    Err(message) => menu.finish_loading(vec![MenuEntry::disabled(message)], cx),
                });
            });
        })
        .detach();
    }
}

enum ChipRows {
    Branches(Vec<weep_git::HistoryRef>),
    Paths(TrackedPaths),
    Author(Option<String>),
}

impl ChipRows {
    fn load(
        repo: &weep_git::Repo,
        which: HistoryChip,
        branch: Option<&str>,
    ) -> Result<Self, &'static str> {
        match which {
            HistoryChip::Branch => repo
                .history_refs()
                .map(Self::Branches)
                .map_err(|_| "Cannot load branches"),
            HistoryChip::Scope => repo
                .tracked_files(branch)
                .map(|files| Self::Paths(TrackedPaths::new(files)))
                .map_err(|_| "Cannot list tracked files"),
            HistoryChip::Author => Ok(Self::Author(repo.user_name())),
        }
    }

    fn entries(
        self,
        root: PathBuf,
        tool: &Entity<HistoryTool>,
        cx: &App,
    ) -> (Vec<MenuEntry>, Option<MenuSearch>) {
        match self {
            Self::Branches(refs) => {
                let entries = refs
                    .into_iter()
                    .map(|r| {
                        let tool = tool.clone();
                        let name = r.history_ref();
                        MenuEntry::custom(r.label(), move |_, cx| {
                            tool.update(cx, |t, cx| t.set_branch(Some(name.clone()), cx));
                        })
                    })
                    .collect();
                (entries, None)
            }
            Self::Paths(paths) => {
                let mut entries = vec![MenuEntry::Section("Recent".into())];
                entries.extend(tool.read(cx).recent_scopes().iter().map(|scope| {
                    let label = match scope {
                        Some(path) => path
                            .strip_prefix(&root)
                            .unwrap_or(path)
                            .to_string_lossy()
                            .replace('\\', "/"),
                        None => crate::git_tool::git_root_label(&root),
                    };
                    scope_row(tool, label, scope.clone())
                }));
                let tool = tool.clone();
                let search = MenuSearch {
                    find: Arc::new(move |query| paths.search(query)),
                    add: Rc::new(move |entries, label| {
                        let path = root.join(label.trim_end_matches('/'));
                        let folder = label.ends_with('/');
                        let row = scope_row(&tool, label, Some(path));
                        // Enter on a directory must not choose a recent
                        // file inside it that also matched the text.
                        if folder {
                            entries.insert(0, row);
                        } else {
                            entries.push(row);
                        }
                    }),
                };
                (entries, Some(search))
            }
            Self::Author(me) => {
                let all = tool.clone();
                let mut entries = vec![MenuEntry::custom("all users", move |_, cx| {
                    all.update(cx, |t, cx| t.set_author(None, cx));
                })];
                if let Some(me) = me {
                    let tool = tool.clone();
                    entries.push(MenuEntry::custom("me", move |_, cx| {
                        let me = Some(AuthorFilter::Me(me.clone()));
                        tool.update(cx, |t, cx| t.set_author(me, cx));
                    }));
                }
                for author in tool.read(cx).authors() {
                    let tool = tool.clone();
                    let name = author.clone();
                    entries.push(MenuEntry::custom(author, move |_, cx| {
                        let author = Some(AuthorFilter::Named(name.clone()));
                        tool.update(cx, |t, cx| t.set_author(author, cx));
                    }));
                }
                (entries, None)
            }
        }
    }
}

fn scope_row(tool: &Entity<HistoryTool>, label: String, scope: Option<PathBuf>) -> MenuEntry {
    let tool = tool.clone();
    MenuEntry::custom(label, move |_, cx| {
        tool.update(cx, |t, cx| t.set_file(scope.clone(), cx));
    })
}

/// Fold paths once on the worker. Two contiguous buffers also make closing
/// a menu cheap in a large checkout. Git paths cannot contain NUL.
struct TrackedPaths {
    names: String,
    folded: String,
}

impl TrackedPaths {
    fn new(files: Vec<String>) -> Self {
        let names = files.join("\0");
        let folded = names.to_lowercase();
        Self { names, folded }
    }

    fn search(&self, query: &str) -> Vec<String> {
        let query = query
            .trim()
            .replace(std::path::MAIN_SEPARATOR, "/")
            .to_lowercase();
        let query = query.strip_prefix("./").unwrap_or(&query);
        if query.is_empty() {
            return Vec::new();
        }
        let prefix = format!("{}/", query.trim_end_matches('/'));
        let mut folder = None;
        let mut hits = Vec::new();
        for (name, folded) in self.names.split('\0').zip(self.folded.split('\0')) {
            if folder.is_none() && folded.starts_with(&prefix) {
                // Unicode case conversion can change byte counts. Take the
                // corresponding slash from the original spelling.
                let depth = prefix.matches('/').count();
                folder = name
                    .match_indices('/')
                    .nth(depth - 1)
                    .map(|(i, _)| name[..=i].to_owned());
            }
            if hits.len() < PATH_RESULTS && folded.contains(query) {
                hits.push(name.to_owned());
            }
            if hits.len() == PATH_RESULTS && folder.is_some() {
                break;
            }
        }
        if let Some(folder) = folder {
            hits.insert(0, folder);
        }
        hits
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn path_search_preserves_literal_matches_and_selects_exact_folders() {
        let paths = TrackedPaths::new(
            [
                "src.txt",
                "src/main.rs",
                "src/Ui/[a].RS",
                "src/ui-test/a.rs",
                "sub/main.rs",
            ]
            .map(String::from)
            .to_vec(),
        );
        assert_eq!(paths.search(" MAIN "), ["src/main.rs", "sub/main.rs"]);
        assert_eq!(paths.search("[a].rs"), ["src/Ui/[a].RS"]);
        assert_eq!(
            paths.search("SRC/ui"),
            ["src/Ui/", "src/Ui/[a].RS", "src/ui-test/a.rs"]
        );
        assert_eq!(paths.search("./src/ui/"), ["src/Ui/", "src/Ui/[a].RS"]);
        #[cfg(windows)]
        assert_eq!(paths.search(r"src\ui\"), ["src/Ui/", "src/Ui/[a].RS"]);
        assert!(paths.search("not-tracked/").is_empty());
        assert!(paths.search("  ").is_empty());
    }

    #[test]
    fn folder_keeps_original_spelling_and_the_full_file_budget() {
        let mut files: Vec<_> = (0..PATH_RESULTS).map(|i| format!("a{i}/İz/m")).collect();
        files.push("İz/Мир/имя.txt".to_string());
        let paths = TrackedPaths::new(files);
        let hits = paths.search("İz");
        assert_eq!(hits.len(), PATH_RESULTS + 1);
        assert_eq!(hits[0], "İz/");
        assert_eq!(hits[1], "a0/İz/m");
        assert_eq!(paths.search("İz/мир"), ["İz/Мир/", "İz/Мир/имя.txt"]);
    }
}
