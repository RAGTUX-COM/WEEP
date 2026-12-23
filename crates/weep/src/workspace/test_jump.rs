//! The test-to-tested jump by name (`weep/goto-test`, "Go to Test or
//! Tested Code"; the C# and F# pack's rung 6, a common tool with no
//! language named): from the type under the caret (the syntax tree's
//! `declared_types`, innermost first, then the types round it), else the
//! file's own name, to the files of its tests by the row's naming rule
//! (`test_names`, `FooTests` and `FooTest` for `Foo`), or from a test to
//! what it tests (`weep_search::counterpart`). The files are found by name
//! in the index among the extensions of the rows that share the rule, and
//! opened at the type of that name where their tree declares one.
//!
//! One found opens; several are a list under the toolbar (the usages'
//! form); none is said. Rider's Test Linker as behaviour (the probe's
//! static lane: naming affixes, a jump both ways); its words are not
//! taken. Offered (Goto, the keymap) only where a language present names
//! its tests (`pack::GOTO_TEST`, rule 4). No chord: IntelliJ's
//! (Ctrl+Shift+T) is Fleet's reopen-closed-tab, which its `intellij` preset keeps.

use super::*;
use crate::list_popup::ListRow;
use std::ops::Range;
use weep_search::counterpart::{self, Counterpart};
use weep_syntax::dotnettypes::DeclaredType;

/// The action on the workspace's root.
pub(in crate::workspace) fn actions(d: Div, cx: &Context<Workspace>) -> Div {
    d.on_action(cx.listener(Workspace::goto_test))
}

/// The notification's and the list's title (WEEP's words, an estimate).
const TITLE: &str = "Go to Test";

/// A place found: the file, the chars of the type's name there (an empty
/// range at its start where no tree declares it).
type Found = (PathBuf, Range<usize>);

impl Workspace {
    /// The types declared round the active editor's caret, innermost
    /// first, with the file's path.
    pub(super) fn types_at_caret(&self, cx: &mut App) -> Option<(PathBuf, Vec<DeclaredType>)> {
        let editor = self.active_editor()?.clone();
        let path = editor.read(cx).path(cx)?;
        let caret = editor.update(cx, |e, cx| e.caret(cx));
        let document = editor.read(cx).document.clone();
        let types = document.update(cx, |d, _| {
            let byte = d.buffer.char_to_byte(caret);
            let text = d.buffer.text();
            let mut types: Vec<DeclaredType> = d
                .syntax()
                .map(|tree| tree.declared_types(&text))
                .unwrap_or_default()
                .into_iter()
                .filter(|t| t.range.start <= byte && byte <= t.range.end)
                .collect();
            types.sort_by_key(|t| t.range.end - t.range.start);
            types
        });
        Some((path, types))
    }

    fn goto_test(&mut self, _: &GotoTest, _: &mut Window, cx: &mut Context<Self>) {
        if self
            .present
            .hidden_actions()
            .contains(&crate::pack::GOTO_TEST)
        {
            cx.propagate();
            return;
        }
        let Some((path, types)) = self.types_at_caret(cx) else {
            return;
        };
        let Some((patterns, extensions)) = crate::pack::test_naming(&path) else {
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            let message = Some(format!("{name} is of no language that names its tests"));
            self.notify(Level::Info, TITLE, message, cx);
            return;
        };
        let stem = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or_default()
            .to_string();
        let mut names: Vec<String> = types.iter().map(|t| t.name.clone()).collect();
        if !names.contains(&stem) {
            names.push(stem);
        }
        // The index's spelling: relative, `/` between parts.
        let this = path
            .strip_prefix(&self.root)
            .map(|p| p.to_string_lossy().replace('\\', "/"))
            .unwrap_or_default();
        let entries = self.file_index.entries();
        let mut asked: Option<Counterpart> = None;
        let mut files: Vec<String> = Vec::new();
        for name in &names {
            let Some(pair) = counterpart::counterpart(name, patterns) else {
                continue;
            };
            files = counterpart::files(entries, pair.names(), &extensions, &this);
            let done = !files.is_empty();
            asked.get_or_insert(pair.clone());
            if done {
                asked = Some(pair);
                break;
            }
        }
        let Some(asked) = asked else { return };
        if files.is_empty() {
            let (what, wanted) = match &asked {
                Counterpart::Tested(names) => ("No tested code found", names.join(" or ")),
                Counterpart::Tests(names) => ("No test found", names.join(" or ")),
            };
            let message = Some(format!("{what}: no file named {wanted} in the workspace"));
            self.notify(Level::Info, TITLE, message, cx);
            return;
        }
        let found: Vec<Found> = files
            .iter()
            .map(|file| {
                // Part by part: on Windows a path of backslashes, as the
                // same file opened another way.
                let full = self.file_index.absolute(file);
                let range = declared_in(&full, asked.names()).unwrap_or(0..0);
                (full, range)
            })
            .collect();
        if let [(path, range)] = found.as_slice() {
            self.record_history(cx);
            self.goto_position(path.clone(), range.start..range.start, cx);
            return;
        }
        let rows = found
            .into_iter()
            .zip(&files)
            .map(|((path, range), file)| {
                let (name, folder) = match file.rsplit_once('/') {
                    Some((folder, name)) => (name.to_string(), Some(folder.to_string())),
                    None => (file.clone(), None),
                };
                let row = ListRow {
                    icon: Some(crate::assets::file_icon(&name)),
                    text: name.into(),
                    detail: None,
                    right: folder.map(Into::into),
                    dirty: false,
                };
                (row, (path, range.start..range.start))
            })
            .collect();
        let title = match asked {
            Counterpart::Tested(_) => "Tested Code",
            Counterpart::Tests(_) => "Tests",
        };
        self.show_list(title.to_string(), rows, cx);
    }
}

/// The chars where the file at `path` declares a type of one of `names`
/// (its tree read from the disk), the first found.
fn declared_in(path: &Path, names: &[String]) -> Option<Range<usize>> {
    let language = weep_syntax::Language::from_path(path)?;
    let text = std::fs::read_to_string(path).ok()?;
    let tree = weep_syntax::structure::SyntaxTree::parse(language, &text)?;
    let ty = tree
        .declared_types(&text)
        .into_iter()
        .find(|t| names.contains(&t.name))?;
    let chars = |byte: usize| text[..byte].chars().count();
    Some(chars(ty.name_range.start)..chars(ty.name_range.end))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_type_is_found_in_its_file() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("CircleTests.cs");
        std::fs::write(
            &file,
            "namespace Demo.Tests;\n\npublic class CircleTests\n{\n}\n",
        )
        .unwrap();
        let range = declared_in(&file, &["CircleTests".to_string()]).unwrap();
        assert_eq!(range, 36..47);
        assert_eq!(declared_in(&file, &["Gone".to_string()]), None);
        let fs = dir.path().join("Shapes.fs");
        std::fs::write(&fs, "module Demo.Shapes\n\ntype Ü = A | B\n").unwrap();
        // Chars, not bytes, after a wide one.
        assert_eq!(declared_in(&fs, &["Ü".to_string()]), Some(25..26));
    }
}
