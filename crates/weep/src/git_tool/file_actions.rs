use super::*;
use crate::menu::MenuEntry;
use std::path::Path;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum FileAction {
    Add,
    Unstage,
    Open,
    Revert,
    ShowHead,
}

impl FileAction {
    fn for_entry(entry: &StatusEntry, also_in_head: bool) -> Vec<Self> {
        if matches!(entry.status, Status::Conflict | Status::Ignored) {
            return Vec::new();
        }
        let mut actions = Vec::new();
        if entry.unstaged {
            actions.push(Self::Add);
        }
        if entry.staged {
            actions.push(Self::Unstage);
        }
        if entry.status != Status::Deleted {
            actions.push(Self::Open);
        }
        if entry.revert_blocker().is_none() {
            actions.push(Self::Revert);
        }
        if also_in_head {
            actions.push(Self::ShowHead);
        }
        actions
    }

    fn label(self, name: &str) -> String {
        match self {
            Self::Add => format!("Add `{name}`"),
            Self::Unstage => format!("Unstage `{name}`"),
            Self::Open => "Open File".into(),
            Self::Revert => format!("Revert `{name}`"),
            Self::ShowHead => "Show Changes from HEAD".into(),
        }
    }
}

impl GitTool {
    pub(super) fn with_file_menu(
        &self,
        row: gpui::Stateful<gpui::Div>,
        entry: &StatusEntry,
        selected: bool,
        cx: &Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let path = entry.path.clone();
        let tool = cx.entity();
        row.relative()
            .when(selected, |row| row.child(self.file_anchor.child()))
            .on_mouse_down(gpui::MouseButton::Right, move |event, _, cx| {
                cx.stop_propagation();
                tool.update(cx, |_, cx| {
                    cx.emit(GitToolEvent::FileMenu {
                        path: path.clone(),
                        at: event.position.into(),
                    });
                });
            })
    }

    pub(super) fn keyboard_file_menu(
        &self,
        path: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let at = self.file_anchor.menu(window.mouse_position());
        cx.emit(GitToolEvent::FileMenu { path, at });
    }

    fn amend_id_for(&self, path: &Path) -> Option<&str> {
        let diff = self.amend_diff()?;
        diff.entries.iter().find(|e| e.path == path)?;
        diff.target_id.as_deref()
    }

    pub(crate) fn file_menu(&self, path: &Path, cx: &Context<Self>) -> Vec<MenuEntry> {
        let Some(entry) = self.entries.iter().find(|e| e.path == path) else {
            return Vec::new();
        };
        if self.conflicts() > 0 {
            return Vec::new();
        }
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        let head = self.amend_id_for(path).map(str::to_owned);
        let mut rows = Vec::new();
        for action in FileAction::for_entry(entry, head.is_some()) {
            if action == FileAction::ShowHead {
                rows.push(MenuEntry::Separator);
            }
            let tool = cx.weak_entity();
            let shown = entry.clone();
            let head = head.clone();
            let mut item = MenuEntry::custom(action.label(&name), move |_, cx| {
                let _ = tool.update(cx, |this, cx| {
                    if this.conflicts() > 0 || !this.entries.contains(&shown) {
                        this.report(Err("The file changed. Review it and try again.".into()), cx);
                        return;
                    }
                    match action {
                        FileAction::Add | FileAction::Unstage => {
                            cx.emit(GitToolEvent::Stage(IndexEdit::files(
                                vec![shown.clone()],
                                action == FileAction::Add,
                            )));
                        }
                        FileAction::Open => {
                            this.head_open = None;
                            cx.emit(GitToolEvent::OpenFile(shown.path.clone()));
                        }
                        FileAction::Revert => cx.emit(GitToolEvent::Revert(shown.clone())),
                        FileAction::ShowHead
                            if this.amend_id_for(&shown.path) == head.as_deref() =>
                        {
                            this.open_head_file(shown.path.clone(), false, cx);
                        }
                        FileAction::ShowHead => {
                            this.report(Err("HEAD changed. Review the current commit.".into()), cx)
                        }
                    }
                });
            });
            if let (FileAction::Open, MenuEntry::Item(row)) = (action, &mut item) {
                row.shortcut = crate::keymap::hint_for(cx, "navigate/edit").map(Into::into);
            }
            rows.push(item);
        }
        rows
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use FileAction::*;

    #[test]
    fn partially_staged_rows_offer_both_directions_and_the_amended_version() {
        let mut row = StatusEntry {
            path: "src/index.js".into(),
            old_path: None,
            staged: true,
            unstaged: true,
            status: Status::Modified,
        };
        assert_eq!(
            FileAction::for_entry(&row, true),
            [Add, Unstage, Open, Revert, ShowHead]
        );
        for status in [
            Status::Recreated,
            Status::Added,
            Status::Renamed,
            Status::Deleted,
        ] {
            row.status = status;
            assert_eq!(
                FileAction::for_entry(&row, false),
                if status == Status::Deleted {
                    vec![Add, Unstage]
                } else {
                    vec![Add, Unstage, Open]
                },
                "{status:?}"
            );
        }
        row.status = Status::Modified;
        row.unstaged = false;
        assert_eq!(FileAction::for_entry(&row, false), [Unstage, Open, Revert]);
        row.staged = false;
        row.unstaged = true;
        row.status = Status::Untracked;
        assert_eq!(FileAction::for_entry(&row, false), [Add, Open, Revert]);
        row.status = Status::Conflict;
        assert!(FileAction::for_entry(&row, true).is_empty());
    }
}
