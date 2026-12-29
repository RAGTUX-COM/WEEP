//! Bookmarks (M12, the common tools): a file and a line with an optional
//! description, every IDE's anonymous line bookmark. Fleet 1.48 has no
//! bookmarks (no action id, settings key, theme key or icon in its
//! inventory), so the ids are WEEP's own (`docs/weep-ids.md`). The
//! behaviour is what RustRover and WebStorm both do in the live pass
//! (`jetbrains-probe/platform/reports/01-common-tools-live.md`, section 2):
//! a toggle at the caret's line and from the gutter's right-click menu, a
//! gutter mark right of the line number beside a breakpoint, a tool listing
//! them by file as `line: text` or `line: description`, next and previous
//! in line order within the file, wrapping.
//!
//! One store for the whole app, keyed by absolute path, as the breakpoints'
//! (`breakpoints.rs`): a file keeps its bookmarks while closed and every
//! view of a document paints the same ones. They follow their file's
//! edits by the breakpoints' rule ([`Tracked`], called from
//! `Document::edit`, through `breakpoints::moved_through`): lines inserted
//! or deleted above move one and a move-line carries it with its text. A
//! bookmark whose line is deleted is kept as **invalid**, as both IDEs keep
//! it: no gutter mark, its old text greyed in the tool, until undo puts it
//! back on its line as a bookmark again (by its [`Bookmark::id`]) or the
//! user deletes it. A rename through WEEP moves them
//! ([`BookmarkStore::rename_path`]); a delete through WEEP drops them
//! ([`BookmarkStore::remove_under`]). A workspace keeps its bookmarks per
//! user, outside the project, in `layout.json` under `bookmarks`
//! ([`persist`]), as the IDEs keep theirs in their own workspace file.
//! Lines are 0-based.
//!
//! The leftovers of M12 (2026-12-24), both from the same live pass:
//!
//! - **Mnemonics.** A bookmark may carry a digit or a letter
//!   ([`mnemonic_of`]). One is unique in its workspace (the registered root
//!   its file is under, [`BookmarkStore::scope_of`]): given to another line
//!   it moves there, the bookmark it was on going ([`take_mnemonic`]); given
//!   again on its own line it removes the bookmark, as a toggle. With one
//!   open workspace inside another a mnemonic belongs to the innermost one
//!   over its file, so both may have a 1: each window goes to its own
//!   first ([`BookmarkStore::find_mnemonic`]), and the outer one's entry
//!   says a mnemonic once, its own ([`once_each`]). The IDEs
//!   ask before a taken one moves (their "Ask Before Rewriting Mnemonic");
//!   WEEP's chooser shows which are taken and where instead.
//! - **Lists.** A workspace's bookmarks lie in named lists ([`Lists`]). A
//!   workspace starts with one, named after its folder (the IDEs' default
//!   list is named after the project), which is all there is until a second
//!   is made: until then nothing of lists shows and `layout.json` keeps the
//!   old array. A new bookmark goes to the default list; deleting a list
//!   deletes its bookmarks. A bookmark under two open workspaces, one
//!   inside the other, lies in a list of each.

use crate::breakpoints::{move_files, moved_through, Before, OnLine, Removed};
use crate::layout::Layout;
use gpui::{App, AppContext, Context, Entity, EventEmitter, Global};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use weep_text::Buffer;

/// A bookmark's glyph in the tui skin, in the gutter and the tool (JetBrains
/// Mono has it; `icon.background.yellow`).
pub const GLYPH: &str = "■";

fn next_id() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Bookmark {
    /// Unique while WEEP runs (not saved): an undo finds the invalid one
    /// it brings back by it.
    pub id: u64,
    pub line: usize,
    /// The user's words for it; `None` shows the line's code (the IDEs'
    /// default).
    pub description: Option<String>,
    /// A digit or an upper-case letter, unique in the workspace.
    pub mnemonic: Option<char>,
    /// The lists it lies in ([`BookmarkList::id`]), at most one of each
    /// open workspace over its file; a workspace with none of its own here
    /// (an old file's) has it in its first list ([`Lists::resolve`]).
    pub lists: Vec<u64>,
}

impl Bookmark {
    pub fn at(line: usize) -> Bookmark {
        Bookmark {
            id: next_id(),
            line,
            description: None,
            mnemonic: None,
            lists: Vec::new(),
        }
    }
}

impl OnLine for Bookmark {
    fn line(&self) -> usize {
        self.line
    }

    fn set_line(&mut self, line: usize) {
        self.line = line;
    }
}

/// A bookmark whose line an edit deleted: where it was and the line's text
/// then.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Invalid {
    pub id: u64,
    pub line: usize,
    pub text: String,
    pub description: Option<String>,
    pub mnemonic: Option<char>,
    pub lists: Vec<u64>,
}

impl Invalid {
    /// The bookmark it was, on the line it was on.
    fn as_bookmark(&self) -> Bookmark {
        Bookmark {
            id: self.id,
            line: self.line,
            description: self.description.clone(),
            mnemonic: self.mnemonic,
            lists: self.lists.clone(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BookmarksEvent {
    /// A file's bookmarks changed (added, removed, renamed, moved), or,
    /// with a workspace's root, its lists.
    Changed(PathBuf),
}

#[derive(Default)]
pub struct BookmarkStore {
    files: BTreeMap<PathBuf, Vec<Bookmark>>,
    invalid: BTreeMap<PathBuf, Vec<Invalid>>,
    /// The open workspaces' roots, each once ([`persist`] to
    /// [`BookmarkStore::workspace_closed`]): a mnemonic's scope.
    roots: Vec<PathBuf>,
    /// Each root's lists; none kept for a root with its one first list.
    lists: BTreeMap<PathBuf, Lists>,
}

/// Where a mnemonic is, for the chooser and the jump.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Taken {
    pub mnemonic: char,
    pub path: PathBuf,
    pub line: usize,
}

impl EventEmitter<BookmarksEvent> for BookmarkStore {}

struct GlobalBookmarks(Entity<BookmarkStore>);

impl Global for GlobalBookmarks {}

impl BookmarkStore {
    pub fn init(cx: &mut App) {
        let store = cx.new(|_| BookmarkStore::default());
        cx.set_global(GlobalBookmarks(store));
    }

    /// The store, when the app made one (a document outside the app has none).
    pub fn try_global(cx: &App) -> Option<Entity<BookmarkStore>> {
        cx.try_global::<GlobalBookmarks>().map(|g| g.0.clone())
    }

    /// One file's bookmarks, sorted by line.
    pub fn in_file(&self, path: &Path) -> &[Bookmark] {
        self.files.get(path).map(Vec::as_slice).unwrap_or(&[])
    }

    /// One file's invalid bookmarks, in the order their lines went.
    pub fn invalid_in(&self, path: &Path) -> &[Invalid] {
        self.invalid.get(path).map(Vec::as_slice).unwrap_or(&[])
    }

    pub fn at(&self, path: &Path, line: usize) -> Option<&Bookmark> {
        self.in_file(path).iter().find(|b| b.line == line)
    }

    /// Every file under `root` with bookmarks, valid or invalid, in path
    /// order.
    pub fn listed(&self, root: &Path) -> Vec<FileBookmarks> {
        let mut paths: Vec<&PathBuf> = self
            .files
            .iter()
            .filter(|(_, l)| !l.is_empty())
            .map(|(p, _)| p)
            .chain(
                self.invalid
                    .iter()
                    .filter(|(_, l)| !l.is_empty())
                    .map(|(p, _)| p),
            )
            .filter(|p| p.starts_with(root))
            .collect();
        paths.sort();
        paths.dedup();
        paths
            .into_iter()
            .map(|p| FileBookmarks {
                path: p.clone(),
                valid: self.in_file(p).to_vec(),
                invalid: self.invalid_in(p).to_vec(),
            })
            .collect()
    }

    /// Any bookmark, valid or invalid, under `root`.
    pub fn any_under(&self, root: &Path) -> bool {
        !self.listed(root).is_empty()
    }

    /// The workspace `path` is in: the longest registered root over it.
    pub fn scope_of(&self, path: &Path) -> Option<&Path> {
        scope_of(&self.roots, path)
    }

    /// A root's lists (the one first list for a root with none kept).
    pub fn lists(&self, root: &Path) -> &Lists {
        static NONE: Lists = Lists {
            lists: Vec::new(),
            default: 0,
        };
        self.lists.get(root).unwrap_or(&NONE)
    }

    /// The lists a new bookmark in `path` goes to: the default one of every
    /// open workspace over it (none for one with its first list alone).
    fn default_lists(&self, path: &Path) -> Vec<u64> {
        let over = self.lists.iter().filter(|(root, _)| path.starts_with(root));
        over.map(|(_, lists)| lists.default_id())
            .filter(|id| *id != 0)
            .collect()
    }

    /// What [`to_json`] writes for `root`: [`BookmarkStore::listed`], each
    /// mnemonic once ([`once_each`]).
    fn to_save(&self, root: &Path) -> Vec<FileBookmarks> {
        let mut files = self.listed(root);
        once_each(&mut files, |p| self.scope_of(p) == Some(root));
        files
    }

    /// Where `weep/bookmarks/goto-<n>` goes in `root`'s window: the
    /// workspace's own bookmark with the mnemonic, else a nested open
    /// workspace's.
    pub fn find_mnemonic(&self, root: &Path, mnemonic: char) -> Option<(PathBuf, usize)> {
        self.files
            .iter()
            .filter(|(p, _)| p.starts_with(root))
            .flat_map(|(p, l)| l.iter().map(move |b| (p, b)))
            .filter(|(_, b)| b.mnemonic == Some(mnemonic))
            .min_by_key(|(p, _)| self.scope_of(p) != Some(root))
            .map(|(p, b)| (p.clone(), b.line))
    }

    /// The mnemonics bookmarks of `scope` hold, valid or invalid, but for
    /// the files `except`.
    fn held(&self, scope: Option<&Path>, except: impl Fn(&Path) -> bool) -> Vec<char> {
        let counts = |p: &Path| scope_of(&self.roots, p) == scope && !except(p);
        let valid = self.files.iter().filter(|(p, _)| counts(p));
        let invalid = self.invalid.iter().filter(|(p, _)| counts(p));
        valid
            .flat_map(|(_, l)| l.iter().filter_map(|b| b.mnemonic))
            .chain(invalid.flat_map(|(_, l)| l.iter().filter_map(|b| b.mnemonic)))
            .collect()
    }

    /// Takes from `path`'s bookmarks the mnemonics in `held`; true when
    /// one went.
    fn yield_mnemonics(&mut self, path: &Path, held: &[char]) -> bool {
        let valid = self.files.get_mut(path).into_iter().flatten();
        let invalid = self.invalid.get_mut(path).into_iter().flatten();
        let mut any = false;
        for m in valid
            .map(|b| &mut b.mnemonic)
            .chain(invalid.map(|b| &mut b.mnemonic))
        {
            if m.is_some_and(|m| held.contains(&m)) {
                *m = None;
                any = true;
            }
        }
        any
    }

    /// The mnemonics in use in `scope` (`None`: the files outside every
    /// workspace), in the chooser's order.
    pub fn taken(&self, scope: Option<&Path>) -> Vec<Taken> {
        let mut out: Vec<Taken> = self
            .files
            .iter()
            .filter(|(p, _)| scope_of(&self.roots, p) == scope)
            .flat_map(|(p, l)| {
                l.iter().filter_map(move |b| {
                    Some(Taken {
                        mnemonic: b.mnemonic?,
                        path: p.clone(),
                        line: b.line,
                    })
                })
            })
            .collect();
        out.sort_by_key(|t| MNEMONICS.find(t.mnemonic));
        out
    }

    /// `weep/bookmarks/toggle-<n>` and the chooser on `line` of `path`:
    /// the line's bookmark takes `mnemonic` from wherever it was in the
    /// workspace, a bookmark being made when the line has none; on the
    /// line that has it already the bookmark goes ([`take_mnemonic`]).
    pub fn toggle_mnemonic(
        &mut self,
        path: &Path,
        line: usize,
        mnemonic: char,
        cx: &mut Context<Self>,
    ) {
        let Some(mnemonic) = mnemonic_of(mnemonic) else {
            return;
        };
        for p in self.took(path, line, mnemonic) {
            self.changed(&p, cx);
        }
    }

    /// [`BookmarkStore::toggle_mnemonic`]'s part; the files that changed.
    fn took(&mut self, path: &Path, line: usize, mnemonic: char) -> Vec<PathBuf> {
        let lists = self.default_lists(path);
        let scope = self.scope_of(path).map(Path::to_path_buf);
        let roots = self.roots.clone();
        let in_scope = |p: &Path| scope_of(&roots, p) == scope.as_deref();
        let mut changed = take_mnemonic(&mut self.files, in_scope, path, line, mnemonic, &lists);
        for (p, l) in self.invalid.iter_mut().filter(|(p, _)| in_scope(p)) {
            for b in l.iter_mut().filter(|b| b.mnemonic == Some(mnemonic)) {
                b.mnemonic = None;
                changed.push(p.clone());
            }
        }
        changed.sort();
        changed.dedup();
        changed
    }

    /// A new list of `root` named `name` (made unlike the others'); its id.
    pub fn create_list(&mut self, root: &Path, name: &str, cx: &mut Context<Self>) -> u64 {
        let id = self
            .lists
            .entry(root.to_path_buf())
            .or_default()
            .create(root, name);
        self.changed(root, cx);
        id
    }

    pub fn rename_list(&mut self, root: &Path, id: u64, name: &str, cx: &mut Context<Self>) {
        if self
            .lists
            .entry(root.to_path_buf())
            .or_default()
            .rename(root, id, name)
        {
            self.changed(root, cx);
        }
    }

    pub fn set_default_list(&mut self, root: &Path, id: u64, cx: &mut Context<Self>) {
        let lists = self.lists.entry(root.to_path_buf()).or_default();
        lists.materialize(root);
        if lists.default_id() != id && lists.lists.iter().any(|l| l.id == id) {
            lists.default = id;
            self.changed(root, cx);
        }
    }

    /// How many bookmarks of `root`, valid or invalid, lie in list `id`.
    pub fn count_in_list(&self, root: &Path, id: u64) -> usize {
        let lists = self.lists(root);
        self.listed(root)
            .iter()
            .map(|f| {
                f.valid
                    .iter()
                    .filter(|b| lists.resolve(&b.lists) == id)
                    .count()
                    + f.invalid
                        .iter()
                        .filter(|b| lists.resolve(&b.lists) == id)
                        .count()
            })
            .sum()
    }

    /// Deletes list `id` of `root` with its bookmarks; not the only list.
    pub fn delete_list(&mut self, root: &Path, id: u64, cx: &mut Context<Self>) {
        let lists = self.lists(root).clone();
        if lists.all(root).len() < 2 || !lists.lists.iter().any(|l| l.id == id) {
            return;
        }
        let mut changed = Vec::new();
        for (p, l) in self.files.iter_mut().filter(|(p, _)| p.starts_with(root)) {
            let before = l.len();
            l.retain(|b| lists.resolve(&b.lists) != id);
            if l.len() != before {
                changed.push(p.clone());
            }
        }
        for (p, l) in self.invalid.iter_mut().filter(|(p, _)| p.starts_with(root)) {
            let before = l.len();
            l.retain(|b| lists.resolve(&b.lists) != id);
            if l.len() != before {
                changed.push(p.clone());
            }
        }
        if let Some(lists) = self.lists.get_mut(root) {
            lists.delete(id);
        }
        changed.sort();
        changed.dedup();
        for p in changed {
            self.changed(&p, cx);
        }
        self.changed(root, cx);
    }

    /// The tool's Move to List: the bookmark with this id, valid or
    /// invalid, into list `list` of the workspace that has it; the lists
    /// it lies in for other workspaces stay.
    pub fn move_to_list(&mut self, path: &Path, id: u64, list: u64, cx: &mut Context<Self>) {
        if self.moved_to_list(path, id, list) {
            self.changed(path, cx);
        }
    }

    fn moved_to_list(&mut self, path: &Path, id: u64, list: u64) -> bool {
        let has = |l: &&Lists| l.lists.iter().any(|l| l.id == list);
        let Some(lists) = self.lists.values().find(has) else {
            return false;
        };
        let valid = self.files.get_mut(path).into_iter().flatten();
        let invalid = self.invalid.get_mut(path).into_iter().flatten();
        let slot = valid
            .map(|b| (b.id, &mut b.lists))
            .chain(invalid.map(|b| (b.id, &mut b.lists)))
            .find(|(i, _)| *i == id);
        match slot {
            Some((_, slot)) if lists.resolve(slot) != list => {
                lists.leave(slot);
                slot.push(list);
                true
            }
            _ => false,
        }
    }

    fn changed(&self, path: &Path, cx: &mut Context<Self>) {
        cx.emit(BookmarksEvent::Changed(path.to_path_buf()));
        cx.notify();
    }

    /// `weep/toggle-bookmark` on `lines` (every caret's): adds one on each
    /// line without one, removes each one there.
    pub fn toggle(&mut self, path: &Path, lines: &[usize], cx: &mut Context<Self>) {
        if lines.is_empty() {
            return;
        }
        let to = self.default_lists(path);
        let list = self.files.entry(path.to_path_buf()).or_default();
        for &line in lines {
            toggle_line(list, line, &to);
        }
        self.changed(path, cx);
    }

    /// The tool's Delete: the bookmark with this id, valid or invalid.
    pub fn remove(&mut self, path: &Path, id: u64, cx: &mut Context<Self>) {
        let mut gone = false;
        if let Some(list) = self.files.get_mut(path) {
            let before = list.len();
            list.retain(|b| b.id != id);
            gone |= list.len() != before;
        }
        if let Some(list) = self.invalid.get_mut(path) {
            let before = list.len();
            list.retain(|b| b.id != id);
            gone |= list.len() != before;
        }
        if gone {
            self.changed(path, cx);
        }
    }

    /// The tool's rename: the description as typed (blank clears it).
    pub fn set_description(&mut self, path: &Path, id: u64, text: &str, cx: &mut Context<Self>) {
        let description = description_field(text);
        let slot = match self
            .files
            .get_mut(path)
            .and_then(|l| l.iter_mut().find(|b| b.id == id))
        {
            Some(b) => Some(&mut b.description),
            None => self
                .invalid
                .get_mut(path)
                .and_then(|l| l.iter_mut().find(|b| b.id == id))
                .map(|b| &mut b.description),
        };
        if let Some(slot) = slot {
            if *slot != description {
                *slot = description;
                self.changed(path, cx);
            }
        }
    }

    /// The description of the bookmark with this id, valid or invalid.
    pub fn description(&self, path: &Path, id: u64) -> Option<Option<String>> {
        self.in_file(path)
            .iter()
            .find(|b| b.id == id)
            .map(|b| b.description.clone())
            .or_else(|| {
                self.invalid_in(path)
                    .iter()
                    .find(|b| b.id == id)
                    .map(|b| b.description.clone())
            })
    }

    /// An edit's outcome ([`Tracked`]): the moved list, the bookmarks whose
    /// lines went, and the invalid ones the moved list holds again.
    fn after_edit(
        &mut self,
        path: &Path,
        moved: Vec<Bookmark>,
        gone: Vec<Invalid>,
        cx: &mut Context<Self>,
    ) {
        if self.edited(path, moved, gone) {
            self.changed(path, cx);
        }
    }

    /// [`BookmarkStore::after_edit`]'s lists; true when they changed.
    fn edited(&mut self, path: &Path, moved: Vec<Bookmark>, gone: Vec<Invalid>) -> bool {
        // The rest of the workspace's; the file's own are `put_back`'s.
        let elsewhere = self.held(self.scope_of(path), |p| p == path);
        let list = put_back(moved, self.in_file(path), self.invalid_in(path), &elsewhere);
        let mut invalid = self.invalid_in(path).to_vec();
        invalid.retain(|i| !list.iter().any(|b| b.id == i.id));
        invalid.extend(gone);
        let list = normalized(list);
        let changed = self.in_file(path) != list.as_slice() || self.invalid_in(path) != invalid;
        if changed {
            self.files.insert(path.to_path_buf(), list);
            self.invalid.insert(path.to_path_buf(), invalid);
        }
        changed
    }

    /// The file or folder moved through WEEP: its bookmarks, and those of
    /// every file in the folder, go with it.
    pub fn rename_path(&mut self, from: &Path, to: &Path, cx: &mut Context<Self>) {
        for path in self.renamed(from, to) {
            self.changed(&path, cx);
        }
    }

    /// [`BookmarkStore::rename_path`]'s moves; the paths that changed. A
    /// file that comes into another workspace leaves behind the mnemonics
    /// taken there.
    fn renamed(&mut self, from: &Path, to: &Path) -> Vec<PathBuf> {
        let mut moves = move_files(&mut self.invalid, from, to);
        moves.extend(move_files(&mut self.files, from, to));
        moves.sort();
        moves.dedup();
        for (old, new) in &moves {
            if self.scope_of(old) != self.scope_of(new) {
                let held = self.held(self.scope_of(new), |p| p == new);
                self.yield_mnemonics(new, &held);
            }
        }
        moves
            .into_iter()
            .flat_map(|(old, new)| [old, new])
            .collect()
    }

    /// The file or folder was deleted through WEEP: its bookmarks go.
    pub fn remove_under(&mut self, path: &Path, cx: &mut Context<Self>) {
        let mut gone = drop_under(&mut self.files, path);
        gone.extend(drop_under(&mut self.invalid, path));
        gone.sort();
        gone.dedup();
        for p in gone {
            self.changed(&p, cx);
        }
    }

    /// A workspace opened on `root` with what its entry holds; the files
    /// that changed. A second window on an open root brings nothing: what
    /// its entry says is what is here.
    ///
    /// A file that has bookmarks already, from a workspace inside or around
    /// this one, keeps them, and each takes from this entry the list it
    /// lies in here ([`same_marks`]) and, when this is the file's innermost
    /// workspace, its mnemonic if it has none.
    fn open(&mut self, root: &Path, saved: Saved) -> Vec<PathBuf> {
        if self.is_open(root) {
            return Vec::new();
        }
        let outside: Vec<PathBuf> = self
            .files
            .keys()
            .chain(self.invalid.keys())
            .filter(|p| p.starts_with(root) && self.scope_of(p).is_none())
            .cloned()
            .collect();
        self.roots.push(root.to_path_buf());
        if !saved.lists.lists.is_empty() {
            self.lists.insert(root.to_path_buf(), saved.lists);
        }
        let Saved {
            mut valid,
            mut invalid,
            ..
        } = saved;
        let mut paths: Vec<PathBuf> = valid.keys().chain(invalid.keys()).cloned().collect();
        paths.sort();
        paths.dedup();
        let mut changed = Vec::new();
        for path in paths {
            let mut valid = valid.remove(&path).unwrap_or_default();
            let mut invalid = invalid.remove(&path).unwrap_or_default();
            let own = self.scope_of(&path) == Some(root);
            let mut held = self.held(self.scope_of(&path), |_| false);
            let here_valid = self.files.entry(path.clone()).or_default();
            let here_invalid = self.invalid.entry(path.clone()).or_default();
            let before = (here_valid.clone(), here_invalid.clone());
            let (any_valid, any_invalid) = (!here_valid.is_empty(), !here_invalid.is_empty());
            if any_valid || any_invalid {
                let rows = |valid: &[Bookmark], invalid: &[Invalid]| -> Vec<Bookmark> {
                    valid
                        .iter()
                        .cloned()
                        .chain(invalid.iter().map(Invalid::as_bookmark))
                        .collect()
                };
                let theirs = rows(&valid, &invalid);
                let mut matched = Vec::new();
                for (t, h) in same_marks(&theirs, &rows(here_valid, here_invalid)) {
                    let (lists, mnemonic) = match here_valid.get_mut(h) {
                        Some(b) => (&mut b.lists, &mut b.mnemonic),
                        None => {
                            let b = &mut here_invalid[h - before.0.len()];
                            (&mut b.lists, &mut b.mnemonic)
                        }
                    };
                    lists.extend(&theirs[t].lists);
                    if own && mnemonic.is_none() {
                        *mnemonic = theirs[t].mnemonic.filter(|m| !held.contains(m));
                        held.extend(*mnemonic);
                    }
                    matched.push(theirs[t].id);
                }
                // Bookmarks made while no workspace had the file say nothing
                // of the others this entry holds, which are kept beside them.
                let beside = outside.contains(&path);
                valid.retain(|b| beside && !matched.contains(&b.id));
                invalid.retain(|b| (beside || !any_invalid) && !matched.contains(&b.id));
            }
            for m in valid
                .iter_mut()
                .map(|b| &mut b.mnemonic)
                .chain(invalid.iter_mut().map(|b| &mut b.mnemonic))
            {
                *m = m.filter(|m| !held.contains(m));
                held.extend(*m);
            }
            here_valid.extend(valid);
            *here_valid = normalized(std::mem::take(here_valid));
            here_invalid.extend(invalid);
            if (&before.0, &before.1) != (&*here_valid, &*here_invalid) {
                changed.push(path);
            }
        }
        changed
    }

    /// Whether a window is open on `root`.
    pub fn is_open(&self, root: &Path) -> bool {
        self.roots.iter().any(|r| r == root)
    }

    /// The last window on `root` closed (`workspace/closing.rs`): it is no
    /// mnemonic's scope any more, and its lists and the bookmarks no other
    /// open workspace is over go, being in `layout.json`.
    pub fn workspace_closed(&mut self, root: &Path, cx: &mut Context<Self>) {
        for path in self.close(root) {
            self.changed(&path, cx);
        }
        cx.notify();
    }

    /// [`BookmarkStore::workspace_closed`]'s part; the files that changed
    /// for a workspace around `root`: one of the closed workspace's
    /// bookmarks gives up a mnemonic the outer one has itself (the closed
    /// one's entry still says it, and gives it back).
    fn close(&mut self, root: &Path) -> Vec<PathBuf> {
        let paths = self.files.keys().chain(self.invalid.keys());
        let mut own: Vec<PathBuf> = paths
            .filter(|p| self.scope_of(p) == Some(root))
            .cloned()
            .collect();
        own.sort();
        own.dedup();
        self.roots.retain(|r| r != root);
        if let Some(lists) = self.lists.remove(root) {
            for b in self.files.values_mut().flatten() {
                lists.leave(&mut b.lists);
            }
            for b in self.invalid.values_mut().flatten() {
                lists.leave(&mut b.lists);
            }
        }
        let outer = own.iter().find_map(|p| self.scope_of(p));
        let held = self.held(outer, |p| own.iter().any(|o| o == p));
        let mut changed = Vec::new();
        for path in own {
            if self.scope_of(&path).is_none() {
                self.files.remove(&path);
                self.invalid.remove(&path);
            } else if self.yield_mnemonics(&path, &held) {
                changed.push(path);
            }
        }
        changed
    }
}

/// A file's bookmarks for the tool.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileBookmarks {
    pub path: PathBuf,
    pub valid: Vec<Bookmark>,
    pub invalid: Vec<Invalid>,
}

// ---- plain logic -----------------------------------------------------------------

/// Adds a bookmark on `line` to a sorted list, or removes the one there;
/// true when it added.
pub fn toggle_line(list: &mut Vec<Bookmark>, line: usize, to: &[u64]) -> bool {
    match list.iter().position(|b| b.line == line) {
        Some(ix) => {
            list.remove(ix);
            false
        }
        None => {
            let ix = list.partition_point(|b| b.line < line);
            list.insert(
                ix,
                Bookmark {
                    lists: to.to_vec(),
                    ..Bookmark::at(line)
                },
            );
            true
        }
    }
}

/// A list sorted by line with one bookmark per line: where two land on one
/// line (an edit joined their lines) the first keeps its place, taking the
/// other's description and mnemonic when it has none.
pub fn normalized(mut list: Vec<Bookmark>) -> Vec<Bookmark> {
    list.sort_by_key(|b| b.line);
    let mut out: Vec<Bookmark> = Vec::with_capacity(list.len());
    for b in list {
        match out.last_mut() {
            Some(last) if last.line == b.line => {
                if last.description.is_none() {
                    last.description = b.description;
                }
                if last.mnemonic.is_none() {
                    last.mnemonic = b.mnemonic;
                }
            }
            _ => out.push(b),
        }
    }
    out
}

/// The mnemonics, in the chooser's order (the IDEs': 1 to 9, 0, A to Z).
pub const MNEMONICS: &str = "1234567890ABCDEFGHIJKLMNOPQRSTUVWXYZ";

/// A typed character as a mnemonic: a digit, or a letter in upper case.
pub fn mnemonic_of(c: char) -> Option<char> {
    let c = c.to_ascii_uppercase();
    MNEMONICS.contains(c).then_some(c)
}

/// The workspace `path` is in: the longest of `roots` over it.
pub fn scope_of<'a>(roots: &'a [PathBuf], path: &Path) -> Option<&'a Path> {
    roots
        .iter()
        .filter(|r| path.starts_with(r))
        .max_by_key(|r| r.components().count())
        .map(PathBuf::as_path)
}

/// `mnemonic` toggled on `line` of `path` among the files `in_scope`: on
/// the line that has it the bookmark goes (a toggle, as the IDEs' chords);
/// else every other bookmark in scope with it goes (the mnemonic moves) and
/// the line's bookmark carries it, one being made in the lists `to` when the
/// line has none. The files that changed.
pub fn take_mnemonic(
    files: &mut BTreeMap<PathBuf, Vec<Bookmark>>,
    in_scope: impl Fn(&Path) -> bool,
    path: &Path,
    line: usize,
    mnemonic: char,
    to: &[u64],
) -> Vec<PathBuf> {
    let here = files
        .get(path)
        .and_then(|l| l.iter().find(|b| b.line == line))
        .map(|b| (b.id, b.mnemonic));
    if let Some((id, Some(m))) = here {
        if m == mnemonic {
            if let Some(l) = files.get_mut(path) {
                l.retain(|b| b.id != id);
            }
            return vec![path.to_path_buf()];
        }
    }
    let mut changed = vec![path.to_path_buf()];
    for (p, l) in files.iter_mut().filter(|(p, _)| in_scope(p)) {
        let before = l.len();
        l.retain(|b| b.mnemonic != Some(mnemonic));
        if l.len() != before {
            changed.push(p.clone());
        }
    }
    let list = files.entry(path.to_path_buf()).or_default();
    match list.iter_mut().find(|b| b.line == line) {
        Some(b) => b.mnemonic = Some(mnemonic),
        None => {
            let ix = list.partition_point(|b| b.line < line);
            list.insert(
                ix,
                Bookmark {
                    mnemonic: Some(mnemonic),
                    lists: to.to_vec(),
                    ..Bookmark::at(line)
                },
            );
        }
    }
    changed.sort();
    changed.dedup();
    changed
}

/// `moved`, a file's bookmarks after an edit, with the ones undo or redo
/// brought back (those not in `before`) as their `invalid` entries have
/// them now: their description, their lists, and their mnemonic unless
/// another bookmark took it meanwhile, in this file or `elsewhere` in the
/// workspace. One with no entry the user deleted meanwhile: it stays gone.
pub fn put_back(
    moved: Vec<Bookmark>,
    before: &[Bookmark],
    invalid: &[Invalid],
    elsewhere: &[char],
) -> Vec<Bookmark> {
    let stayed = |b: &Bookmark| before.iter().any(|x| x.id == b.id);
    let mut taken = elsewhere.to_vec();
    taken.extend(
        moved
            .iter()
            .filter(|b| stayed(b))
            .filter_map(|b| b.mnemonic),
    );
    moved
        .into_iter()
        .filter_map(|b| {
            if stayed(&b) {
                return Some(b);
            }
            let kept = invalid.iter().find(|i| i.id == b.id)?;
            let mnemonic = kept.mnemonic.filter(|m| !taken.contains(m));
            taken.extend(mnemonic);
            Some(Bookmark {
                line: b.line,
                mnemonic,
                ..kept.as_bookmark()
            })
        })
        .collect()
}

/// `files` with each mnemonic once, as a workspace's entry holds them: one
/// belongs to the innermost open workspace of its file, so of two the one
/// on a bookmark that is the workspace's `own` stays, a nested workspace's
/// being in that one's entry; between nested ones the first in path order,
/// a valid bookmark before an invalid one.
fn once_each(files: &mut [FileBookmarks], own: impl Fn(&Path) -> bool) {
    let mut seen: Vec<char> = Vec::new();
    let mut once = |m: &mut Option<char>| {
        *m = m.filter(|m| !seen.contains(m));
        seen.extend(*m);
    };
    for nested in [false, true] {
        for f in files.iter_mut().filter(|f| own(&f.path) != nested) {
            f.valid.iter_mut().for_each(|b| once(&mut b.mnemonic));
        }
        for f in files.iter_mut().filter(|f| own(&f.path) != nested) {
            f.invalid.iter_mut().for_each(|b| once(&mut b.mnemonic));
        }
    }
}

/// Which of `here` each of `theirs`, one file's bookmarks as two entries
/// have them, is, as places in both. Two entries were written at different
/// times, so a bookmark may lie on another line in each: by the line,
/// mnemonic and description together, then by the mnemonic or the
/// description alone, then by the line, then, when as many are left on both
/// sides, in their order.
fn same_marks(theirs: &[Bookmark], here: &[Bookmark]) -> Vec<(usize, usize)> {
    let mut left: Vec<usize> = (0..theirs.len()).collect();
    let mut free: Vec<usize> = (0..here.len()).collect();
    let mut out = Vec::new();
    type Same = fn(&Bookmark, &Bookmark) -> bool;
    let rules: [Same; 3] = [
        |a, b| (a.line, a.mnemonic, &a.description) == (b.line, b.mnemonic, &b.description),
        |a, b| {
            (a.mnemonic.is_some() && a.mnemonic == b.mnemonic)
                || (a.description.is_some() && a.description == b.description)
        },
        |a, b| a.line == b.line,
    ];
    for same in rules {
        left.retain(|&t| {
            let Some(ix) = free.iter().position(|&h| same(&theirs[t], &here[h])) else {
                return true;
            };
            out.push((t, free.remove(ix)));
            false
        });
    }
    if left.len() == free.len() {
        left.sort_by_key(|&t| theirs[t].line);
        free.sort_by_key(|&h| here[h].line);
        out.extend(left.into_iter().zip(free));
    }
    out
}

/// A row of the mnemonic chooser.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChooserRow {
    pub mnemonic: char,
    /// Where it is taken, as `name:line` (1-based); `None` when free.
    pub place: Option<String>,
    /// Taken by the very line it is chosen for: choosing it removes the
    /// bookmark.
    pub here: bool,
}

/// The chooser's rows for `line` of `path`: every mnemonic in the IDEs'
/// order with where it is taken, and the row it opens on (the first free
/// one, else the first).
pub fn chooser_rows(taken: &[Taken], path: &Path, line: usize) -> (Vec<ChooserRow>, usize) {
    let rows: Vec<ChooserRow> = MNEMONICS
        .chars()
        .map(|mnemonic| {
            let at = taken.iter().find(|t| t.mnemonic == mnemonic);
            ChooserRow {
                mnemonic,
                place: at.map(|t| {
                    let name = t
                        .path
                        .file_name()
                        .map(|n| n.to_string_lossy().to_string())
                        .unwrap_or_default();
                    format!("{name}:{}", t.line + 1)
                }),
                here: at.is_some_and(|t| t.path == path && t.line == line),
            }
        })
        .collect();
    let first = rows.iter().position(|r| r.place.is_none()).unwrap_or(0);
    (rows, first)
}

/// One named list of a workspace's bookmarks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BookmarkList {
    /// Unique while WEEP runs (not saved; the file names lists by name).
    pub id: u64,
    pub name: String,
}

/// A workspace's lists, in the order they were made. Empty stands for the
/// one first list every workspace has, named after its folder ([`all`]).
///
/// [`all`]: Lists::all
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Lists {
    pub lists: Vec<BookmarkList>,
    /// The default list's id; one no list has means the first.
    pub default: u64,
}

/// The one of `lists` a bookmark in the lists `ids` lies in, else the
/// first (0 with none).
pub fn resolve(lists: &[BookmarkList], ids: &[u64]) -> u64 {
    lists
        .iter()
        .find(|l| ids.contains(&l.id))
        .or(lists.first())
        .map_or(0, |l| l.id)
}

/// The first list's name: the workspace's folder's.
pub fn first_list_name(root: &Path) -> String {
    root.file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| root.display().to_string())
}

impl Lists {
    /// Every list, the first one included when none was kept.
    pub fn all(&self, root: &Path) -> Vec<BookmarkList> {
        if self.lists.is_empty() {
            vec![BookmarkList {
                id: 0,
                name: first_list_name(root),
            }]
        } else {
            self.lists.clone()
        }
    }

    /// The one of these lists a bookmark in `ids` lies in, else the first.
    pub fn resolve(&self, ids: &[u64]) -> u64 {
        resolve(&self.lists, ids)
    }

    /// The list a new bookmark goes to.
    pub fn default_id(&self) -> u64 {
        self.resolve(&[self.default])
    }

    /// Takes these lists out of a bookmark's.
    fn leave(&self, ids: &mut Vec<u64>) {
        ids.retain(|id| !self.lists.iter().any(|l| l.id == *id));
    }

    /// Whether the tool shows lists at all: only with more than one.
    pub fn shown(&self) -> bool {
        self.lists.len() > 1
    }

    /// Whether the old file form says it all: the one first list under
    /// its own name.
    pub fn plain(&self, root: &Path) -> bool {
        match self.lists.as_slice() {
            [] => true,
            [one] => one.name == first_list_name(root),
            _ => false,
        }
    }

    fn materialize(&mut self, root: &Path) {
        if self.lists.is_empty() {
            self.lists.push(BookmarkList {
                id: next_id(),
                name: first_list_name(root),
            });
        }
    }

    /// `name` as a list's name unlike every other's (`except` its own):
    /// trimmed, "New List" when blank (the IDEs' default name), a number
    /// after it while another has it.
    fn free_name(&self, name: &str, except: Option<u64>) -> String {
        let name = match name.trim() {
            "" => "New List",
            n => n,
        };
        let taken = |n: &str| {
            self.lists
                .iter()
                .any(|l| Some(l.id) != except && l.name == n)
        };
        if !taken(name) {
            return name.to_string();
        }
        (2..)
            .map(|n| format!("{name} {n}"))
            .find(|n| !taken(n))
            .unwrap_or_default()
    }

    /// A new list after the others; its id.
    pub fn create(&mut self, root: &Path, name: &str) -> u64 {
        self.materialize(root);
        let id = next_id();
        let name = self.free_name(name, None);
        self.lists.push(BookmarkList { id, name });
        id
    }

    /// True when the name changed (a blank one changes nothing).
    pub fn rename(&mut self, root: &Path, id: u64, name: &str) -> bool {
        if name.trim().is_empty() {
            return false;
        }
        self.materialize(root);
        let id = self.resolve(&[id]);
        let name = self.free_name(name, Some(id));
        match self.lists.iter_mut().find(|l| l.id == id) {
            Some(l) if l.name != name => {
                l.name = name;
                true
            }
            _ => false,
        }
    }

    /// Drops list `id` unless it is the only one; the default passes to
    /// the first list when it was the default.
    pub fn delete(&mut self, id: u64) -> bool {
        if self.lists.len() < 2 || !self.lists.iter().any(|l| l.id == id) {
            return false;
        }
        self.lists.retain(|l| l.id != id);
        true
    }
}

/// A description field's text as a description: blank is none.
pub fn description_field(text: &str) -> Option<String> {
    let text = text.trim();
    (!text.is_empty()).then(|| text.to_string())
}

/// A bookmark's one-based line, with its description or code when available.
pub fn row_text(line: usize, description: Option<&str>, line_text: Option<&str>) -> String {
    let words = match description {
        Some(d) => d,
        None => line_text.unwrap_or_default().trim(),
    };
    if words.is_empty() {
        format!("Line {}", line + 1)
    } else {
        format!("{}: {words}", line + 1)
    }
}

/// `weep/next-bookmark` (`back` false) and `weep/previous-bookmark` from
/// `line`: the next of the file's bookmarked `lines` (sorted) in line
/// order, wrapping within the file, as both IDEs go; `None` when there is
/// none to go to (no bookmarks, or only the one on the caret's line).
pub fn step(lines: &[usize], line: usize, back: bool) -> Option<usize> {
    let found = if back {
        lines
            .iter()
            .rev()
            .find(|&&l| l < line)
            .or_else(|| lines.last())
    } else {
        lines.iter().find(|&&l| l > line).or_else(|| lines.first())
    };
    found.copied().filter(|&l| l != line)
}

/// Drops the entries at and under `path` (by whole components); the files
/// that had any.
fn drop_under<T>(files: &mut BTreeMap<PathBuf, Vec<T>>, path: &Path) -> Vec<PathBuf> {
    let gone: Vec<PathBuf> = files
        .keys()
        .filter(|p| p.starts_with(path))
        .cloned()
        .collect();
    gone.into_iter()
        .filter(|p| files.remove(p).is_some_and(|l| !l.is_empty()))
        .collect()
}

/// The bookmarks of `before` (with their lines' texts before the edit) that
/// `moved` no longer holds: their lines went.
fn gone_lines(before: &[(Bookmark, String)], moved: &[Bookmark]) -> Vec<Invalid> {
    before
        .iter()
        .filter(|(b, _)| !moved.iter().any(|m| m.id == b.id))
        .map(|(b, text)| Invalid {
            id: b.id,
            line: b.line,
            text: text.clone(),
            description: b.description.clone(),
            mnemonic: b.mnemonic,
            lists: b.lists.clone(),
        })
        .collect()
}

// ---- following the edits ---------------------------------------------------------

/// A document's bookmarks taken before an edit (`Document::edit`), to be
/// moved through it afterwards, as `breakpoints::Tracked` does.
pub struct Tracked {
    store: Entity<BookmarkStore>,
    path: PathBuf,
    before: Before<Bookmark>,
    texts: Vec<(Bookmark, String)>,
}

impl Tracked {
    /// `None` for a file without any, live or deleted (or no path).
    pub fn before_edit(
        path: Option<&Path>,
        buffer: &Buffer,
        removed: &Removed<Bookmark>,
        cx: &App,
    ) -> Option<Tracked> {
        let path = path?;
        let store = BookmarkStore::try_global(cx)?;
        let list = store.read(cx).in_file(path).to_vec();
        if list.is_empty() && removed.is_empty() {
            return None;
        }
        let rows = buffer.line_count();
        let texts = list
            .iter()
            .map(|b| {
                let text = if b.line < rows {
                    buffer.line(b.line)
                } else {
                    String::new()
                };
                (b.clone(), text)
            })
            .collect();
        Some(Tracked {
            store,
            path: path.to_path_buf(),
            before: Before::take(list, buffer),
            texts,
        })
    }

    pub fn after_edit(self, buffer: &Buffer, removed: &mut Removed<Bookmark>, cx: &mut App) {
        let moved = moved_through(self.before, buffer, removed);
        let gone = gone_lines(&self.texts, &moved);
        let path = self.path;
        self.store
            .update(cx, |store, cx| store.after_edit(&path, moved, gone, cx));
    }
}

// ---- kept with the workspace -------------------------------------------------------

/// What `layout.json` holds, by absolute path.
#[derive(Debug, Default)]
pub struct Saved {
    pub valid: BTreeMap<PathBuf, Vec<Bookmark>>,
    pub invalid: BTreeMap<PathBuf, Vec<Invalid>>,
    /// Empty for the old form and for a workspace with its first list alone.
    pub lists: Lists,
}

/// The bookmarks under `root` as `layout.json`'s `bookmarks`. A row: the
/// file relative to the root, the 0-based line, the description and the
/// mnemonic when there is one; an invalid one with `"invalid": true` and
/// its line's old `text`.
///
/// With the first list alone under its own name ([`Lists::plain`]) the
/// value is the array of rows, the form since M12. Otherwise an object:
/// `"lists"` (each `{"name"}`, in order, the default one with
/// `"default": true`) and `"marks"`, the rows, each outside the first list
/// with its `"list"`'s name.
pub fn to_json(root: &Path, files: &[FileBookmarks], lists: &Lists) -> Value {
    let all = lists.all(root);
    let first = all.first().map(|l| l.id);
    let list_name = |ids: &[u64]| {
        let id = lists.resolve(ids);
        (Some(id) != first)
            .then(|| all.iter().find(|l| l.id == id).map(|l| l.name.clone()))
            .flatten()
    };
    let mut rows = Vec::new();
    for f in files {
        let Ok(rel) = f.path.strip_prefix(root) else {
            continue;
        };
        let rel = rel.to_string_lossy().replace('\\', "/");
        let more = |row: &mut Value, d: &Option<String>, m: Option<char>, lists: &[u64]| {
            if let Some(d) = d {
                row["description"] = Value::String(d.clone());
            }
            if let Some(m) = m {
                row["mnemonic"] = Value::String(m.to_string());
            }
            if let Some(name) = list_name(lists) {
                row["list"] = Value::String(name);
            }
        };
        for b in &f.valid {
            let mut row = json!({"path": rel, "line": b.line});
            more(&mut row, &b.description, b.mnemonic, &b.lists);
            rows.push(row);
        }
        for b in &f.invalid {
            let mut row = json!({"path": rel, "line": b.line, "invalid": true, "text": b.text});
            more(&mut row, &b.description, b.mnemonic, &b.lists);
            rows.push(row);
        }
    }
    if lists.plain(root) {
        return Value::Array(rows);
    }
    let default = lists.default_id();
    let lists: Vec<Value> = all
        .iter()
        .map(|l| {
            let mut v = json!({"name": l.name});
            if l.id == default {
                v["default"] = Value::Bool(true);
            }
            v
        })
        .collect();
    json!({"lists": lists, "marks": rows})
}

/// `layout.json`'s value as the store's lists, in either form of
/// [`to_json`]; unreadable rows are skipped, a row naming no known list
/// lies in the first, and a mnemonic stays with the first row that has it.
pub fn from_json(root: &Path, value: Option<&Value>) -> Saved {
    let mut saved = Saved::default();
    let rows = match value {
        Some(Value::Object(o)) => {
            for l in o
                .get("lists")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
            {
                let Some(name) = l.get("name").and_then(Value::as_str) else {
                    continue;
                };
                let name = saved.lists.free_name(name, None);
                let id = next_id();
                if l.get("default").and_then(Value::as_bool) == Some(true) {
                    saved.lists.default = id;
                }
                saved.lists.lists.push(BookmarkList { id, name });
            }
            o.get("marks")
        }
        other => other,
    };
    let mut mnemonics = Vec::new();
    for row in rows.and_then(Value::as_array).into_iter().flatten() {
        let (Some(path), Some(line)) = (
            row.get("path").and_then(Value::as_str),
            row.get("line").and_then(Value::as_u64),
        ) else {
            continue;
        };
        let description = row
            .get("description")
            .and_then(Value::as_str)
            .and_then(description_field);
        let mnemonic = row
            .get("mnemonic")
            .and_then(Value::as_str)
            .and_then(|m| m.chars().next())
            .and_then(mnemonic_of)
            .filter(|m| !mnemonics.contains(m));
        mnemonics.extend(mnemonic);
        let lists = row
            .get("list")
            .and_then(Value::as_str)
            .and_then(|name| saved.lists.lists.iter().find(|l| l.name == name))
            .or(saved.lists.lists.first())
            .map(|l| vec![l.id])
            .unwrap_or_default();
        let line = line as usize;
        if row.get("invalid").and_then(Value::as_bool) == Some(true) {
            saved
                .invalid
                .entry(root.join(path))
                .or_default()
                .push(Invalid {
                    id: next_id(),
                    line,
                    text: row
                        .get("text")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_string(),
                    description,
                    mnemonic,
                    lists,
                });
        } else {
            saved
                .valid
                .entry(root.join(path))
                .or_default()
                .push(Bookmark {
                    id: next_id(),
                    line,
                    description,
                    mnemonic,
                    lists,
                });
        }
    }
    saved
}

/// A workspace's bookmarks across launches: loads the ones `layout.json`
/// holds for `root` into the store ([`BookmarkStore::open`]), then writes
/// them back whenever one under `root`, or its lists, changes. Lives as long
/// as `cx`'s entity (the workspace), and writes nothing once `root`'s last
/// window closed: something may keep the workspace alive, and the store has
/// let go of what it would write.
pub fn persist<T: 'static>(root: PathBuf, cx: &mut Context<T>) {
    let Some(store) = BookmarkStore::try_global(cx) else {
        return;
    };
    let saved = from_json(&root, Layout::load_bookmarks(&root).as_ref());
    store.update(cx, |store, cx| {
        for path in store.open(&root, saved) {
            store.changed(&path, cx);
        }
    });
    cx.subscribe(&store, move |_, store, event: &BookmarksEvent, cx| {
        let BookmarksEvent::Changed(path) = event;
        let store = store.read(cx);
        if path.starts_with(&root) && store.is_open(&root) {
            let value = to_json(&root, &store.to_save(&root), store.lists(&root));
            Layout::save_bookmarks(&root, value);
        }
    })
    .detach();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(list: &[Bookmark]) -> Vec<usize> {
        list.iter().map(|b| b.line).collect()
    }

    fn with(line: usize, description: &str) -> Bookmark {
        Bookmark {
            description: Some(description.into()),
            ..Bookmark::at(line)
        }
    }

    #[test]
    fn a_toggle_adds_in_order_and_removes() {
        let mut list = Vec::new();
        assert!(toggle_line(&mut list, 5, &[]));
        assert!(toggle_line(&mut list, 2, &[]));
        assert!(toggle_line(&mut list, 9, &[7]));
        assert_eq!(lines(&list), [2, 5, 9]);
        // A new one lies in the list it was made for.
        assert_eq!(list[2].lists, [7]);
        assert!(!toggle_line(&mut list, 5, &[]));
        assert_eq!(lines(&list), [2, 9]);
        // Each has its own id.
        assert_ne!(list[0].id, list[1].id);
    }

    #[test]
    fn two_on_one_line_become_one_keeping_a_description() {
        let list = normalized(vec![Bookmark::at(4), Bookmark::at(1), with(4, "parse")]);
        assert_eq!(lines(&list), [1, 4]);
        assert_eq!(list[1].description.as_deref(), Some("parse"));
        // The first's own description stays.
        let list = normalized(vec![with(2, "a"), with(2, "b")]);
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].description.as_deref(), Some("a"));
    }

    #[test]
    fn a_row_reads_line_colon_text_or_description() {
        assert_eq!(row_text(0, None, Some("    let x = 1;")), "1: let x = 1;");
        assert_eq!(row_text(11, None, None), "Line 12");
        assert_eq!(row_text(12, None, Some("    ")), "Line 13");
        assert_eq!(
            row_text(2, Some("entry point"), Some("fn main() {")),
            "3: entry point"
        );
        assert_eq!(
            description_field("  entry point "),
            Some("entry point".into())
        );
        assert_eq!(description_field("   "), None);
    }

    #[test]
    fn next_and_previous_go_in_line_order_and_wrap_within_the_file() {
        // The live pass: 3 -> 15 -> 19 -> 15 going on from 19 wraps to 3.
        let marks = [2, 14, 18];
        assert_eq!(step(&marks, 0, false), Some(2));
        assert_eq!(step(&marks, 2, false), Some(14));
        assert_eq!(step(&marks, 14, false), Some(18));
        assert_eq!(step(&marks, 18, false), Some(2));
        assert_eq!(step(&marks, 30, false), Some(2));
        assert_eq!(step(&marks, 14, true), Some(2));
        assert_eq!(step(&marks, 2, true), Some(18));
        assert_eq!(step(&marks, 10, true), Some(2));
    }

    #[test]
    fn nothing_to_step_to() {
        assert_eq!(step(&[], 0, false), None);
        assert_eq!(step(&[3], 3, false), None);
        assert_eq!(step(&[3], 3, true), None);
        assert_eq!(step(&[3], 0, true), Some(3));
    }

    #[test]
    fn a_rename_moves_and_a_delete_drops_by_whole_components() {
        let path = PathBuf::from;
        let mut files = BTreeMap::from([
            (path("/w/src/a.rs"), vec![Bookmark::at(1)]),
            (path("/w/src/in/b.rs"), vec![Bookmark::at(2)]),
            (path("/w/srcx/c.rs"), vec![Bookmark::at(3)]),
        ]);
        let moved = move_files(&mut files, Path::new("/w/src"), Path::new("/w/lib"));
        assert_eq!(moved.len(), 2);
        assert!(files.contains_key(&path("/w/lib/in/b.rs")));
        let gone = drop_under(&mut files, Path::new("/w/lib"));
        assert_eq!(gone, vec![path("/w/lib/a.rs"), path("/w/lib/in/b.rs")]);
        let keys: Vec<PathBuf> = files.keys().cloned().collect();
        assert_eq!(keys, vec![path("/w/srcx/c.rs")]);
        // One file.
        assert_eq!(drop_under(&mut files, Path::new("/w/srcx/c.rs")).len(), 1);
        assert!(files.is_empty());
    }

    #[test]
    fn layout_round_trip_relative_to_the_root() {
        let root = Path::new("/w");
        let files = vec![
            FileBookmarks {
                path: PathBuf::from("/w/src/a.rs"),
                valid: vec![Bookmark::at(1), with(8, "the loop")],
                invalid: vec![Invalid {
                    id: 99,
                    line: 4,
                    text: "    gone();".into(),
                    description: None,
                    mnemonic: None,
                    lists: Vec::new(),
                }],
            },
            FileBookmarks {
                path: PathBuf::from("/elsewhere/x.rs"),
                valid: vec![Bookmark::at(0)],
                invalid: Vec::new(),
            },
        ];
        let json = to_json(root, &files, &Lists::default());
        assert_eq!(
            json,
            json!([
                {"path": "src/a.rs", "line": 1},
                {"path": "src/a.rs", "line": 8, "description": "the loop"},
                {"path": "src/a.rs", "line": 4, "invalid": true, "text": "    gone();"},
            ])
        );
        let back = from_json(root, Some(&json));
        assert_eq!(back.valid.len(), 1);
        let a = &back.valid[&PathBuf::from("/w/src/a.rs")];
        assert_eq!(lines(a), [1, 8]);
        assert_eq!(a[1].description.as_deref(), Some("the loop"));
        let gone = &back.invalid[&PathBuf::from("/w/src/a.rs")];
        assert_eq!((gone[0].line, gone[0].text.as_str()), (4, "    gone();"));
        // Unreadable rows are skipped.
        let bad = json!([{"path": "a.rs"}, {"line": 2}, 3, {"path": "b.rs", "line": 0}]);
        assert_eq!(from_json(root, Some(&bad)).valid.len(), 1);
        assert!(from_json(root, None).valid.is_empty());
    }

    fn marked(line: usize, mnemonic: char) -> Bookmark {
        Bookmark {
            mnemonic: Some(mnemonic),
            ..Bookmark::at(line)
        }
    }

    fn mnemonics(files: &BTreeMap<PathBuf, Vec<Bookmark>>) -> Vec<(String, usize, Option<char>)> {
        files
            .iter()
            .flat_map(|(p, l)| {
                l.iter()
                    .map(move |b| (p.display().to_string(), b.line, b.mnemonic))
            })
            .collect()
    }

    #[test]
    fn a_typed_character_is_a_digit_or_an_upper_case_letter() {
        assert_eq!(mnemonic_of('3'), Some('3'));
        assert_eq!(mnemonic_of('q'), Some('Q'));
        assert_eq!(mnemonic_of('Q'), Some('Q'));
        assert_eq!(mnemonic_of('-'), None);
        assert_eq!(mnemonic_of('é'), None);
        assert_eq!(MNEMONICS.chars().count(), 36);
    }

    #[test]
    fn a_mnemonic_is_unique_in_its_workspace_and_moves() {
        let a = PathBuf::from("/w/a.rs");
        let b = PathBuf::from("/w/b.rs");
        let other = PathBuf::from("/other/c.rs");
        let mut files = BTreeMap::from([
            (a.clone(), vec![Bookmark::at(2), marked(5, '1')]),
            (other.clone(), vec![marked(0, '1')]),
        ]);
        let in_w = |p: &Path| p.starts_with("/w");
        // On a line without a bookmark in another file: 1 moves there, the
        // bookmark it was on goes, another workspace's 1 stays.
        let changed = take_mnemonic(&mut files, in_w, &b, 7, '1', &[4]);
        assert_eq!(changed, vec![a.clone(), b.clone()]);
        assert_eq!(
            mnemonics(&files),
            vec![
                ("/other/c.rs".into(), 0, Some('1')),
                ("/w/a.rs".into(), 2, None),
                ("/w/b.rs".into(), 7, Some('1')),
            ]
        );
        // The new bookmark lies in the default list it was handed.
        assert_eq!(files[&b][0].lists, [4]);
        // On an anonymous bookmark: it takes the mnemonic and stays itself.
        let id = files[&a][0].id;
        take_mnemonic(&mut files, in_w, &a, 2, '1', &[4]);
        assert_eq!((files[&a][0].id, files[&a][0].mnemonic), (id, Some('1')));
        assert!(files[&b].is_empty());
        // Another mnemonic on the same line replaces it.
        take_mnemonic(&mut files, in_w, &a, 2, 'K', &[4]);
        assert_eq!((files[&a][0].id, files[&a][0].mnemonic), (id, Some('K')));
        // The same again on its own line: the toggle removes the bookmark.
        let changed = take_mnemonic(&mut files, in_w, &a, 2, 'K', &[4]);
        assert_eq!(changed, vec![a.clone()]);
        assert!(files[&a].is_empty());
        assert_eq!(files[&other][0].mnemonic, Some('1'));
    }

    #[test]
    fn two_joined_on_one_line_keep_a_mnemonic() {
        let list = normalized(vec![Bookmark::at(3), marked(3, '7')]);
        assert_eq!((list.len(), list[0].mnemonic), (1, Some('7')));
    }

    #[test]
    fn the_chooser_shows_which_are_taken_and_opens_on_a_free_one() {
        let taken = vec![
            Taken {
                mnemonic: '1',
                path: PathBuf::from("/w/src/a.rs"),
                line: 4,
            },
            Taken {
                mnemonic: 'B',
                path: PathBuf::from("/w/b.rs"),
                line: 0,
            },
        ];
        let (rows, first) = chooser_rows(&taken, Path::new("/w/src/a.rs"), 4);
        assert_eq!(rows.len(), 36);
        assert_eq!(
            rows[0],
            ChooserRow {
                mnemonic: '1',
                place: Some("a.rs:5".into()),
                here: true
            }
        );
        // 1 is taken: the list opens on 2.
        assert_eq!(
            (first, rows[1].mnemonic, rows[1].place.clone()),
            (1, '2', None)
        );
        assert_eq!((rows[9].mnemonic, rows[10].mnemonic), ('0', 'A'));
        assert_eq!(
            rows[11],
            ChooserRow {
                mnemonic: 'B',
                place: Some("b.rs:1".into()),
                here: false
            }
        );
    }

    #[test]
    fn the_scope_is_the_longest_root_over_a_file() {
        let roots = [PathBuf::from("/w"), PathBuf::from("/w/in")];
        assert_eq!(
            scope_of(&roots, Path::new("/w/a.rs")),
            Some(Path::new("/w"))
        );
        assert_eq!(
            scope_of(&roots, Path::new("/w/in/a.rs")),
            Some(Path::new("/w/in"))
        );
        assert_eq!(scope_of(&roots, Path::new("/x/a.rs")), None);
    }

    #[test]
    fn lists_start_as_one_named_after_the_folder() {
        let root = Path::new("/home/me/proj");
        let mut lists = Lists::default();
        assert_eq!(
            lists.all(root),
            vec![BookmarkList {
                id: 0,
                name: "proj".into()
            }]
        );
        assert!(!lists.shown());
        assert!(lists.plain(root));
        assert_eq!(lists.default_id(), 0);
        // A second list keeps the first, which old bookmarks (list 0) lie in.
        let parser = lists.create(root, " Parser ");
        let all = lists.all(root);
        assert_eq!(
            all.iter().map(|l| l.name.as_str()).collect::<Vec<_>>(),
            ["proj", "Parser"]
        );
        assert!(lists.shown());
        assert!(!lists.plain(root));
        assert_eq!(lists.resolve(&[]), all[0].id);
        assert_eq!(lists.default_id(), all[0].id);
        // Names differ; a blank one is "New List".
        let again = lists.create(root, "Parser");
        let blank = lists.create(root, "  ");
        let name = |id| {
            lists
                .lists
                .iter()
                .find(|l| l.id == id)
                .unwrap()
                .name
                .clone()
        };
        assert_eq!(name(again), "Parser 2");
        assert_eq!(name(blank), "New List");
        // Rename: its own name is no clash, another's is, a blank changes nothing.
        assert!(!lists.rename(root, parser, "Parser"));
        assert!(!lists.rename(root, parser, " "));
        assert!(lists.rename(root, parser, "New List"));
        assert_eq!(lists.lists[1].name, "New List 2");
        // The default deleted: the first is the default again.
        lists.default = parser;
        assert_eq!(lists.default_id(), parser);
        assert!(lists.delete(parser));
        assert_eq!(lists.default_id(), all[0].id);
        assert!(!lists.delete(parser));
        // The only list stays.
        let mut one = Lists::default();
        assert!(!one.delete(0));
        one.materialize(root);
        let id = one.lists[0].id;
        assert!(!one.delete(id));
        assert!(one.plain(root));
        assert!(one.rename(root, id, "mine"));
        assert!(!one.plain(root));
    }

    /// The text of a `layout.json` entry's `bookmarks` as M12 wrote it.
    const OLD: &str = r#"[
        {"path": "src/a.rs", "line": 1},
        {"path": "src/a.rs", "line": 8, "description": "the loop"},
        {"path": "src/a.rs", "line": 4, "invalid": true, "text": "    gone();"}
    ]"#;

    #[test]
    fn the_old_file_reads_into_the_first_list_and_writes_back_alike() {
        let root = Path::new("/w");
        let old: Value = serde_json::from_str(OLD).unwrap();
        let saved = from_json(root, Some(&old));
        assert!(saved.lists.lists.is_empty());
        let path = PathBuf::from("/w/src/a.rs");
        let a = &saved.valid[&path];
        assert_eq!(lines(a), [1, 8]);
        assert!(a.iter().all(|b| b.mnemonic.is_none() && b.lists.is_empty()));
        assert_eq!(a[1].description.as_deref(), Some("the loop"));
        assert_eq!(saved.invalid[&path][0].text, "    gone();");
        // With no list made and no mnemonic set the file stays as it was.
        let files = vec![FileBookmarks {
            path,
            valid: a.clone(),
            invalid: saved.invalid[&PathBuf::from("/w/src/a.rs")].clone(),
        }];
        assert_eq!(to_json(root, &files, &saved.lists), old);
    }

    #[test]
    fn mnemonics_and_lists_round_trip() {
        let root = Path::new("/w");
        let mut lists = Lists::default();
        let parser = lists.create(root, "Parser");
        lists.default = parser;
        let first = lists.lists[0].id;
        let files = vec![FileBookmarks {
            path: PathBuf::from("/w/a.rs"),
            valid: vec![
                Bookmark {
                    lists: vec![first],
                    ..marked(1, '3')
                },
                Bookmark {
                    lists: vec![parser],
                    ..with(8, "the loop")
                },
            ],
            invalid: vec![Invalid {
                id: 99,
                line: 4,
                text: "gone();".into(),
                description: None,
                mnemonic: Some('Q'),
                lists: vec![parser],
            }],
        }];
        let json = to_json(root, &files, &lists);
        assert_eq!(
            json,
            json!({
                "lists": [{"name": "w"}, {"name": "Parser", "default": true}],
                "marks": [
                    {"path": "a.rs", "line": 1, "mnemonic": "3"},
                    {"path": "a.rs", "line": 8, "description": "the loop", "list": "Parser"},
                    {"path": "a.rs", "line": 4, "invalid": true, "text": "gone();",
                     "mnemonic": "Q", "list": "Parser"},
                ]
            })
        );
        let back = from_json(root, Some(&json));
        let names: Vec<&str> = back.lists.lists.iter().map(|l| l.name.as_str()).collect();
        assert_eq!(names, ["w", "Parser"]);
        let (first, parser) = (back.lists.lists[0].id, back.lists.lists[1].id);
        assert_eq!(back.lists.default_id(), parser);
        let a = &back.valid[&PathBuf::from("/w/a.rs")];
        assert_eq!((a[0].mnemonic, &a[0].lists), (Some('3'), &vec![first]));
        assert_eq!((a[1].mnemonic, &a[1].lists), (None, &vec![parser]));
        let gone = &back.invalid[&PathBuf::from("/w/a.rs")][0];
        assert_eq!((gone.mnemonic, &gone.lists), (Some('Q'), &vec![parser]));
        // A mnemonic written twice stays with the first row; a list no
        // longer there is the first list; a bad mnemonic is none.
        let odd = json!({
            "lists": [{"name": "w"}, {"name": "w"}, {"nome": 1}],
            "marks": [
                {"path": "a.rs", "line": 1, "mnemonic": "3"},
                {"path": "b.rs", "line": 2, "mnemonic": "3", "list": "Gone"},
                {"path": "b.rs", "line": 5, "mnemonic": "?"},
                {"path": "b.rs", "line": 6, "mnemonic": "k"},
            ]
        });
        let back = from_json(root, Some(&odd));
        let names: Vec<&str> = back.lists.lists.iter().map(|l| l.name.as_str()).collect();
        assert_eq!(names, ["w", "w 2"]);
        let b = &back.valid[&PathBuf::from("/w/b.rs")];
        assert_eq!(
            b.iter().map(|b| b.mnemonic).collect::<Vec<_>>(),
            [None, None, Some('K')]
        );
        assert_eq!(b[0].lists, [back.lists.lists[0].id]);
    }

    const FILE: &str = "/w/a.rs";

    /// A document driven as `Document::edit` drives it, over a store with
    /// its file's bookmarks.
    struct Doc {
        buffer: Buffer,
        cursor: weep_text::Cursor,
        store: BookmarkStore,
        removed: Removed<Bookmark>,
    }

    impl Doc {
        fn new(text: &str, at: &[usize]) -> Doc {
            let buffer = Buffer::new(text);
            let cursor = weep_text::Cursor::new(&buffer);
            let list = at.iter().map(|&l| Bookmark::at(l)).collect();
            let store = BookmarkStore {
                files: BTreeMap::from([(PathBuf::from(FILE), list)]),
                roots: vec![PathBuf::from("/w")],
                ..Default::default()
            };
            Doc {
                buffer,
                cursor,
                store,
                removed: Removed::default(),
            }
        }

        fn list(&self) -> &[Bookmark] {
            self.store.in_file(Path::new(FILE))
        }

        fn invalid(&self) -> &[Invalid] {
            self.store.invalid_in(Path::new(FILE))
        }

        fn edit(&mut self, f: impl FnOnce(&mut weep_text::Cursor, &mut Buffer)) {
            let list = self.list().to_vec();
            let texts: Vec<(Bookmark, String)> = list
                .iter()
                .map(|b| (b.clone(), self.buffer.line(b.line)))
                .collect();
            let before = Before::take(list, &self.buffer);
            f(&mut self.cursor, &mut self.buffer);
            let moved = moved_through(before, &self.buffer, &mut self.removed);
            let gone = gone_lines(&texts, &moved);
            self.store.edited(Path::new(FILE), moved, gone);
        }

        /// The store's part of `toggle_mnemonic` on `line`.
        fn take(&mut self, line: usize, m: char) {
            self.store.took(Path::new(FILE), line, m);
        }
    }

    const CODE: &str = "fn main() {\n    let a = 1;\n    let b = 2;\n    let c = 3;\n}\n";

    #[test]
    fn bookmarks_follow_typing_and_move_line() {
        let mut d = Doc::new(CODE, &[2]);
        d.store.files.get_mut(Path::new(FILE)).unwrap()[0].description = Some("b".into());
        // Two lines typed above move it down.
        d.edit(|c, b| {
            c.goto(b, 0, 0);
            c.insert(b, "// one\n// two\n")
        });
        assert_eq!(lines(d.list()), [4]);
        // Move-line carries it with its text, description and all.
        d.edit(|c, b| {
            c.goto(b, 4, 4);
            c.move_line(b, true)
        });
        assert_eq!(d.buffer.line(3), "    let b = 2;");
        assert_eq!(lines(d.list()), [3]);
        assert_eq!(d.list()[0].description.as_deref(), Some("b"));
    }

    #[test]
    fn a_deleted_line_leaves_it_invalid_until_undo() {
        let mut d = Doc::new(CODE, &[2]);
        let id = d.list()[0].id;
        d.edit(|c, b| {
            c.goto(b, 2, 0);
            c.delete_line(b)
        });
        assert!(d.list().is_empty());
        assert_eq!(d.invalid().len(), 1);
        assert_eq!(
            (
                d.invalid()[0].id,
                d.invalid()[0].line,
                d.invalid()[0].text.as_str()
            ),
            (id, 2, "    let b = 2;")
        );
        // Undo: a bookmark again on its line, no longer invalid.
        d.edit(|c, b| c.undo(b));
        assert_eq!(lines(d.list()), [2]);
        assert_eq!(d.list()[0].id, id);
        assert!(d.invalid().is_empty());
        // Redo: invalid again.
        d.edit(|c, b| c.redo(b));
        assert!(d.list().is_empty());
        assert_eq!(d.invalid().len(), 1);
    }

    fn at_file(d: &Doc) -> Vec<(usize, Option<char>)> {
        d.list().iter().map(|b| (b.line, b.mnemonic)).collect()
    }

    /// Deletes the line of a bookmark with 1, gives 1 to `other`, undoes.
    fn one_taken_meanwhile(marked_line: usize, other: usize) -> Doc {
        let mut d = Doc::new(CODE, &[]);
        d.take(marked_line, '1');
        d.edit(|c, b| {
            c.goto(b, marked_line, 0);
            c.delete_line(b)
        });
        assert_eq!(d.invalid()[0].mnemonic, Some('1'));
        d.take(other, '1');
        d.edit(|c, b| c.undo(b));
        d
    }

    #[test]
    fn a_restored_bookmark_keeps_its_mnemonic_only_while_no_other_took_it() {
        // The line that took it lies after the restored one, then before.
        let d = one_taken_meanwhile(1, 2);
        assert_eq!(at_file(&d), [(1, None), (3, Some('1'))]);
        let d = one_taken_meanwhile(3, 0);
        assert_eq!(at_file(&d), [(0, Some('1')), (3, None)]);
        // In another file of the workspace.
        let mut d = Doc::new(CODE, &[]);
        d.take(1, '1');
        d.edit(|c, b| {
            c.goto(b, 1, 0);
            c.delete_line(b)
        });
        d.store.took(Path::new("/w/b.rs"), 9, '1');
        d.edit(|c, b| c.undo(b));
        assert_eq!(at_file(&d), [(1, None)]);
        // Nobody took it: it comes back with it.
        let mut d = Doc::new(CODE, &[]);
        d.take(1, '1');
        d.edit(|c, b| {
            c.goto(b, 1, 0);
            c.delete_line(b)
        });
        d.edit(|c, b| c.undo(b));
        assert_eq!(at_file(&d), [(1, Some('1'))]);
    }

    #[test]
    fn what_was_done_to_an_invalid_bookmark_outlives_the_undo() {
        let mut d = Doc::new(CODE, &[1, 2]);
        let root = Path::new("/w");
        let lists = d.store.lists.entry(root.into()).or_default();
        let parser = lists.create(root, "Parser");
        for _ in 0..2 {
            d.edit(|c, b| {
                c.goto(b, 1, 0);
                c.delete_line(b)
            });
        }
        assert_eq!((d.list().len(), d.invalid().len()), (0, 2));
        let (moved, deleted) = (d.invalid()[0].id, d.invalid()[1].id);
        assert!(d.store.moved_to_list(Path::new(FILE), moved, parser));
        assert!(!d.store.moved_to_list(Path::new(FILE), moved, parser));
        let invalid = d.store.invalid.get_mut(Path::new(FILE)).unwrap();
        invalid[0].description = Some("the first".into());
        // The tool's Delete on the other.
        invalid.retain(|i| i.id != deleted);
        for _ in 0..2 {
            d.edit(|c, b| c.undo(b));
        }
        assert_eq!(d.buffer.line(2), "    let b = 2;");
        assert_eq!(lines(d.list()), [1]);
        let b = &d.list()[0];
        assert_eq!((b.id, &b.lists), (moved, &vec![parser]));
        assert_eq!(b.description.as_deref(), Some("the first"));
        assert!(d.invalid().is_empty());
    }

    // ---- workspaces inside one another ----

    const OUTER: &str = "/w";
    const INNER: &str = "/w/in";

    /// The store with the entries' texts of `layout.json` opened in order.
    fn opened(entries: &[(&str, &Value)]) -> BookmarkStore {
        let mut store = BookmarkStore::default();
        for (root, entry) in entries {
            open(&mut store, root, entry);
        }
        store
    }

    fn open(store: &mut BookmarkStore, root: &str, entry: &Value) {
        let root = Path::new(root);
        store.open(root, from_json(root, Some(entry)));
    }

    /// What [`persist`] writes for `root`.
    fn entry(store: &BookmarkStore, root: &str) -> Value {
        let root = Path::new(root);
        to_json(root, &store.to_save(root), store.lists(root))
    }

    fn outer_entry() -> Value {
        json!({
            "lists": [{"name": "w", "default": true}, {"name": "Parser"}],
            "marks": [
                {"path": "in/a.rs", "line": 1, "list": "Parser"},
                {"path": "in/a.rs", "line": 5, "description": "loop", "list": "Parser"},
                {"path": "in/a.rs", "line": 7, "invalid": true, "text": "x", "list": "Parser"},
                {"path": "z.rs", "line": 3, "list": "Parser"},
            ]
        })
    }

    fn inner_entry() -> Value {
        json!({
            "lists": [{"name": "in"}, {"name": "Later", "default": true}],
            "marks": [
                {"path": "a.rs", "line": 1, "list": "Later"},
                {"path": "a.rs", "line": 5, "description": "loop"},
                {"path": "a.rs", "line": 7, "invalid": true, "text": "x", "list": "Later"},
            ]
        })
    }

    #[test]
    fn a_save_keeps_the_lists_of_each_workspace_over_a_file() {
        let (outer, inner) = (outer_entry(), inner_entry());
        for order in [
            [(INNER, &inner), (OUTER, &outer)],
            [(OUTER, &outer), (INNER, &inner)],
        ] {
            let mut store = opened(&order);
            assert_eq!(entry(&store, OUTER), outer);
            assert_eq!(entry(&store, INNER), inner);
            // Moved in the inner one, it stays where it was in the outer.
            let first = store.lists(Path::new(INNER)).lists[0].id;
            let path = Path::new("/w/in/a.rs");
            let id = store.in_file(path)[0].id;
            assert!(store.moved_to_list(path, id, first));
            assert_eq!(entry(&store, OUTER), outer);
            assert_eq!(entry(&store, INNER)["marks"][0].get("list"), None);
            // A new one lies in the default list of each.
            store.took(path, 9, 'K');
            let new = &entry(&store, INNER)["marks"][2];
            assert_eq!(
                (&new["mnemonic"], &new["list"]),
                (&json!("K"), &json!("Later"))
            );
            assert_eq!(entry(&store, OUTER)["marks"][2].get("list"), None);
        }
    }

    #[test]
    fn a_bookmark_moved_since_the_other_entry_was_written_keeps_its_list() {
        // The inner workspace was open alone while a line went in at the top.
        let inner = json!([
            {"path": "a.rs", "line": 2},
            {"path": "a.rs", "line": 6, "description": "loop"},
            {"path": "a.rs", "line": 8, "invalid": true, "text": "x"},
        ]);
        let store = opened(&[(INNER, &inner), (OUTER, &outer_entry())]);
        let saved = entry(&store, OUTER);
        let of = |ix: usize| {
            (
                saved["marks"][ix]["line"].clone(),
                &saved["marks"][ix]["list"],
            )
        };
        let parser = json!("Parser");
        assert_eq!(of(0), (json!(2), &parser));
        assert_eq!(of(1), (json!(6), &parser));
        assert_eq!(of(2), (json!(8), &parser));
        assert_eq!(of(3), (json!(3), &parser));
        assert_eq!(entry(&store, INNER), inner);
    }

    #[test]
    fn one_file_in_two_entries_is_matched_mark_by_mark() {
        let theirs = [
            marked(3, '1'),
            with(5, "a"),
            Bookmark::at(9),
            Bookmark::at(4),
        ];
        let here = [
            Bookmark::at(4),
            with(6, "a"),
            marked(4, '1'),
            Bookmark::at(20),
        ];
        let mut found = same_marks(&theirs, &here);
        found.sort();
        assert_eq!(found, [(0, 2), (1, 1), (2, 3), (3, 0)]);
        // As many are not left: the odd ones are nobody's.
        assert_eq!(same_marks(&theirs[2..], &here[..1]), [(1, 0)]);
        assert_eq!(same_marks(&theirs[2..3], &here[..2]), []);
    }

    #[test]
    fn a_mnemonic_is_the_innermost_workspaces_and_said_once() {
        let outer = json!([
            {"path": "in/a.rs", "line": 1},
            {"path": "in/a.rs", "line": 2, "mnemonic": "2"},
            {"path": "z.rs", "line": 3, "mnemonic": "1"},
        ]);
        let inner = json!([
            {"path": "a.rs", "line": 1, "mnemonic": "1"},
            {"path": "a.rs", "line": 2, "mnemonic": "2"},
        ]);
        for order in [
            [(INNER, &inner), (OUTER, &outer)],
            [(OUTER, &outer), (INNER, &inner)],
        ] {
            let mut store = opened(&order);
            // Both have their 1, and the outer's entry says it once: its own.
            assert_eq!(entry(&store, INNER), inner);
            assert_eq!(entry(&store, OUTER), outer);
            let goes = |store: &BookmarkStore, root: &str, m| {
                let found = store.find_mnemonic(Path::new(root), m);
                found.map(|(p, line)| (p.to_path_buf(), line))
            };
            let a = |line| Some((PathBuf::from("/w/in/a.rs"), line));
            assert_eq!(goes(&store, INNER, '1'), a(1));
            assert_eq!(goes(&store, OUTER, '1'), Some(("/w/z.rs".into(), 3)));
            assert_eq!(goes(&store, OUTER, '2'), a(2));
            // Read again as written, nothing goes.
            let saved = entry(&store, OUTER);
            assert_eq!(entry(&opened(&[(OUTER, &saved)]), OUTER), saved);
            // The inner one closed: one scope, the outer's own 1 stays.
            assert_eq!(store.close(Path::new(INNER)), [PathBuf::from("/w/in/a.rs")]);
            assert_eq!(entry(&store, OUTER), outer);
            assert_eq!(store.taken(Some(Path::new(OUTER))).len(), 2);
            // Opened again, it has its 1 back.
            open(&mut store, INNER, &inner);
            assert_eq!(entry(&store, INNER), inner);
            assert_eq!(entry(&store, OUTER), outer);
        }
    }

    #[test]
    fn two_nested_workspaces_with_one_mnemonic_are_said_once() {
        let one = json!([{"path": "a.rs", "line": 1, "mnemonic": "1"}]);
        let store = opened(&[("/w/p", &one), ("/w/q", &one), (OUTER, &json!([]))]);
        assert_eq!(
            entry(&store, OUTER),
            json!([
                {"path": "p/a.rs", "line": 1, "mnemonic": "1"},
                {"path": "q/a.rs", "line": 1},
            ])
        );
        assert_eq!(entry(&store, "/w/q"), one);
    }

    #[test]
    fn a_closed_workspace_is_forgotten() {
        let one = json!([{"path": "a.rs", "line": 1, "mnemonic": "1"}]);
        let mut store = opened(&[("/p", &inner_entry()), ("/q", &one)]);
        let out = Path::new("/p/a.rs");
        store.close(Path::new("/p"));
        assert!(!store.is_open(Path::new("/p")));
        assert_eq!(store.scope_of(out), None);
        assert!(store.in_file(out).is_empty() && store.invalid_in(out).is_empty());
        assert!(store.lists.is_empty() && store.default_lists(out).is_empty());
        assert_eq!(entry(&store, "/q"), one);
        // Its file bookmarked from another window while it is closed: opened
        // again, it has that one beside its own.
        store.took(out, 20, '3');
        open(&mut store, "/p", &inner_entry());
        assert_eq!(lines(store.in_file(out)), [1, 5, 20]);
        assert_eq!(store.invalid_in(out).len(), 1);
        // A second window on it changes nothing.
        let before = entry(&store, "/p");
        assert!(store
            .open(Path::new("/p"), from_json(Path::new("/p"), Some(&one)))
            .is_empty());
        assert_eq!(entry(&store, "/p"), before);
    }

    #[test]
    fn a_file_moved_into_another_workspace_yields_a_taken_mnemonic() {
        let one = json!([
            {"path": "a.rs", "line": 1, "mnemonic": "1"},
            {"path": "a.rs", "line": 2, "mnemonic": "2"},
        ]);
        let other = json!([{"path": "b.rs", "line": 1, "mnemonic": "1"}]);
        let mut store = opened(&[("/p", &one), ("/q", &other)]);
        store.renamed(Path::new("/p/a.rs"), Path::new("/q/a.rs"));
        let got: Vec<_> = store
            .in_file(Path::new("/q/a.rs"))
            .iter()
            .map(|b| b.mnemonic)
            .collect();
        assert_eq!(got, [None, Some('2')]);
        assert_eq!(entry(&store, "/p"), json!([]));
    }
}
