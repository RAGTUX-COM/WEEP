//! Git > Current File. Never reread the right side from disk: it may be unsaved.

use super::*;
use crate::diff_view::DiffSource;
use crate::git_tool::HISTORY_LIMIT;
use crate::menu::MenuEntry;
use anyhow::{ensure, Context as _};
use weep_git::{CommitLog, HistoryRef, Repo};

#[derive(Clone, Copy)]
enum Picker {
    Branch,
    Commit,
}

#[derive(PartialEq, Eq)]
pub(super) struct CurrentFile {
    document: EntityId,
    version: u64,
    path: PathBuf,
}

fn in_repository(root: &Path, path: &Path) -> bool {
    path.strip_prefix(root).is_ok_and(|rel| {
        !rel.as_os_str().is_empty()
            && rel
                .components()
                .all(|c| matches!(c, std::path::Component::Normal(_)))
    })
}

struct Comparison {
    repo: Repo,
    file: CurrentFile,
    request: u64,
    head: Head,
}

#[derive(PartialEq, Eq)]
struct Head {
    branch: String,
    tip: Option<String>,
}

impl Head {
    fn read(repo: &Repo) -> anyhow::Result<Self> {
        // Read both in one process on a local branch. Detached HEAD and
        // unborn branches can still be compared with another branch.
        if let Ok(head) = repo.current_branch_head() {
            return Ok(Self {
                branch: head.branch,
                tip: Some(head.id),
            });
        }
        Ok(Self {
            branch: repo.branch().context("Cannot read the current branch")?,
            tip: repo.head_id(),
        })
    }
}

struct Choice {
    label: String,
    reference: String,
    // At a rename Git reports the new name, then the old name further back.
    historical_path: Option<PathBuf>,
}

impl From<HistoryRef> for Choice {
    fn from(branch: HistoryRef) -> Self {
        Self {
            label: branch.label(),
            reference: branch.history_ref(),
            historical_path: None,
        }
    }
}

fn commit_choices(mut log: CommitLog) -> Vec<Choice> {
    log.commits
        .into_iter()
        .map(|commit| Choice {
            label: format!("{}  {}", commit.short_id, commit.summary),
            historical_path: log.matched_paths.remove(&commit.id),
            reference: commit.id,
        })
        .collect()
}

impl Comparison {
    fn load(
        repo: Repo,
        file: CurrentFile,
        request: u64,
        picker: Picker,
    ) -> anyhow::Result<(Self, Vec<Choice>)> {
        let head = Head::read(&repo)?;
        let choices = match picker {
            Picker::Branch => repo.history_refs()?.into_iter().map(Choice::from).collect(),
            Picker::Commit => {
                let id = head.tip.as_deref().context("No commits on this branch")?;
                let path = repo.index_path_at_head(&file.path)?;
                commit_choices(repo.commit_log(Some(id), Some(&path), HISTORY_LIMIT + 1)?)
            }
        };
        Ok((
            Self {
                repo,
                file,
                request,
                head,
            },
            choices,
        ))
    }

    fn current(&self, ws: &Workspace, cx: &App) -> bool {
        let branch = ws.git_tool.read(cx).sync_branch();
        ws.current_revision(self.request, &self.repo)
            && ws.comparison_file(cx).as_ref() == Some(&self.file)
            && branch.is_none_or(|b| b == self.head.branch)
    }

    fn entries(
        self: Arc<Self>,
        choices: Vec<Choice>,
        picker: Picker,
        cx: &mut Context<Workspace>,
    ) -> Vec<MenuEntry> {
        if choices.is_empty() {
            return vec![MenuEntry::disabled(match picker {
                Picker::Branch => "No branches",
                Picker::Commit => "No commits for this file",
            })];
        }
        let mut rows = Vec::new();
        let mut remote = false;
        for (index, choice) in choices.into_iter().enumerate() {
            if matches!(picker, Picker::Commit) && index == HISTORY_LIMIT {
                rows.push(MenuEntry::disabled(format!(
                    "Showing the latest {HISTORY_LIMIT} commits"
                )));
                break;
            }
            if !remote && choice.reference.starts_with("refs/remotes/") {
                rows.push(MenuEntry::Section("Remote Branches".into()));
                remote = true;
            }
            let workspace = cx.weak_entity();
            let comparison = self.clone();
            rows.push(MenuEntry::custom(choice.label, move |_, cx| {
                let _ = workspace.update(cx, |ws, cx| {
                    let path = choice
                        .historical_path
                        .as_ref()
                        .unwrap_or(&comparison.file.path);
                    ws.compare_file(
                        comparison.clone(),
                        choice.reference.clone(),
                        path.clone(),
                        cx,
                    )
                });
            }));
        }
        rows
    }

    fn read(&self, reference: &str, path: &Path) -> anyhow::Result<(String, String)> {
        let (id, text) = self.repo.compare_file_text(reference, path)?;
        ensure!(
            Head::read(&self.repo)? == self.head,
            "The current branch or commit changed. Reopen the comparison."
        );
        let renamed = if path != self.file.path.as_path() {
            path.file_name().and_then(|n| n.to_str())
        } else {
            None
        };
        let source = reference
            .strip_prefix("refs/heads/")
            .or_else(|| reference.strip_prefix("refs/remotes/"))
            .or(renamed)
            .map_or_else(|| format!("{id:.7}"), |name| format!("{name} ({id:.7})"));
        let old = match weep_text::normalise_endings(&text) {
            std::borrow::Cow::Owned(lf) => lf,
            std::borrow::Cow::Borrowed(_) => text,
        };
        Ok((source, old))
    }
}

impl Workspace {
    pub(super) fn comparison_file(&self, cx: &App) -> Option<CurrentFile> {
        let repo = self.repo.as_ref()?;
        let document = &self.active_editor()?.read(cx).document;
        let doc = document.read(cx);
        let path = doc.path.as_ref()?;
        if !in_repository(&repo.root, path)
            || doc.too_big().is_some()
            || doc.buffer.rope().len_bytes() as u64 > weep_search::grep::BIG_FILE_BYTES
        {
            return None;
        }
        Some(CurrentFile {
            document: document.entity_id(),
            version: doc.buffer.version(),
            path: path.clone(),
        })
    }

    pub(super) fn git_compare_with_branch(
        &mut self,
        _: &GitCompareWithBranch,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.pick_file_revision(Picker::Branch, window, cx);
    }

    pub(super) fn git_compare_with_commit(
        &mut self,
        _: &GitCompareWithCommit,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.pick_file_revision(Picker::Commit, window, cx);
    }

    fn pick_file_revision(&mut self, picker: Picker, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(repo), Some(file)) = (self.repo.clone(), self.comparison_file(cx)) else {
            self.notify_error(
                "Compare File",
                "Open a text file in this repository first.".into(),
                cx,
            );
            return;
        };
        let request = self.begin_revision(cx);
        let branch = self.git_tool.read(cx).sync_branch();
        let at = self.branch_anchor.position(window, cx);
        let placeholder = match picker {
            Picker::Branch => "Branch",
            Picker::Commit => "Search commits",
        };
        let menu = cx.new(|cx| {
            ContextMenu::loading("Loading…", at, cx)
                .with_filter(placeholder, window, cx)
                .with_max_width(crate::theme::metrics::WORKSPACE_MENU_MAX_WIDTH)
        });
        let id = menu.entity_id();
        self.show_menu(menu, cx);
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_spawn(async move { Comparison::load(repo, file, request, picker) })
                .await;
            let _ = this.update(cx, |this, cx| {
                let Some(menu) = this.menu.as_ref().filter(|m| m.entity_id() == id) else {
                    return;
                };
                let rows = match result {
                    Ok((compare, choices))
                        if compare.current(this, cx)
                            && branch.as_deref().is_none_or(|b| b == compare.head.branch) =>
                    {
                        Ok(Arc::new(compare).entries(choices, picker, cx))
                    }
                    Ok(_) => Err("File or branch changed".to_owned()),
                    Err(error) => Err(error.to_string()),
                };
                menu.update(cx, |m, cx| match rows {
                    Ok(rows) => m.finish_filter_loading(rows, None, cx),
                    Err(error) => m.finish_loading(vec![MenuEntry::disabled(error)], cx),
                });
            });
        })
        .detach();
    }

    fn compare_file(
        &mut self,
        comparison: Arc<Comparison>,
        reference: String,
        path: PathBuf,
        cx: &mut Context<Self>,
    ) {
        if !comparison.current(self, cx) {
            self.notify_error(
                "Compare File",
                "File or branch changed. Reopen the comparison.".into(),
                cx,
            );
            return;
        }
        cx.spawn(async move |this, cx| {
            let read = comparison.clone();
            let result = cx
                .background_spawn(async move { read.read(&reference, &path) })
                .await;
            let _ = this.update(cx, |this, cx| {
                if !comparison.current(this, cx) {
                    return;
                }
                let (source, old) = match result {
                    Ok(pair) => pair,
                    Err(error) => {
                        return this.notify_error("Cannot compare file", format!("{error:#}"), cx)
                    }
                };
                let Some(editor) = this.active_editor() else {
                    return;
                };
                let doc = editor.read(cx).document.read(cx);
                let title = format!("{} · {source} ↔ Editor", doc.title());
                let new = doc.buffer.text();
                if old == new {
                    this.notify(Level::Info, title, Some("No differences".into()), cx);
                    return;
                }
                let source =
                    DiffSource::texts(title.clone(), Some(comparison.file.path.clone()), old, new);
                let view = cx.new(|cx| DiffView::custom(title, vec![source], cx));
                this.open_diff_tab(view, cx);
            });
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identically_named_branches_keep_their_own_namespace() {
        let branch = |remote| {
            Choice::from(HistoryRef {
                name: "origin/topic".into(),
                at_head: true,
                remote,
            })
        };
        assert_eq!(branch(false).label, "* origin/topic");
        assert_eq!(branch(false).reference, "refs/heads/origin/topic");
        assert_eq!(branch(true).reference, "refs/remotes/origin/topic");
    }

    #[test]
    fn history_picker_keeps_the_full_id_and_the_path_before_a_rename() {
        let id = "a".repeat(40);
        let original = PathBuf::from("repo/old name.txt");
        let rows = commit_choices(CommitLog {
            commits: weep_git::parse_log(&format!("{id}\0aaaaaaa\0A\0date\0First revision\0\0\0")),
            matched_paths: [(id.clone(), original.clone())].into(),
        });
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].label, "aaaaaaa  First revision");
        assert_eq!(rows[0].reference, id);
        assert_eq!(rows[0].historical_path.as_ref(), Some(&original));
    }

    #[test]
    fn a_path_outside_the_repository_cannot_turn_into_whole_project_history() {
        let root = Path::new("repo");
        assert!(in_repository(root, Path::new("repo/src/文件.txt")));
        assert!(!in_repository(root, root));
        assert!(!in_repository(root, Path::new("repo-other/a")));
        assert!(!in_repository(root, Path::new("repo/../a")));
    }
}
