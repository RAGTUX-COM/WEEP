//! M12 (the common tools, lane 8): what Goto lacked against every IDE's
//! Search Everywhere (the platform diff, section 5): run configurations,
//! Git's branches and commits, the Snapshots tool's snapshots, and the
//! file's snippets.
//!
//! Fleet's Goto tab lists files and symbols under "Found" and has no group
//! or filter for any of these, so with a typed query each kind is a group
//! of its own under its header after "Found" (`weep_search::everywhere`:
//! the matching, the groups' order, the bounds), at most
//! [`ev::GROUP_ROWS`] rows each. WEEP's own `weep/goto/git` opens a titled
//! list of the branches and commits alone ([`GotoMode::Git`]), as
//! `weep/insert-live-template` opens the snippets'.
//!
//! Rule 4: run rows only with a run.json, branch and commit rows only in a
//! git repository, snapshot rows only when there are snapshots, snippet rows
//! only with an editor. The Git kinds are read on the background executor
//! once Goto is open and a query is typed (or `weep/goto/git` asks), once
//! per opening, the log bounded to [`ev::COMMIT_LIMIT`] commits.
//!
//! Enter (the live pass of both IDEs, `jetbrains-probe/platform/reports/
//! 01-common-tools-live.md`, section 6): a branch shows its log in the
//! History tool with its tip selected and is never checked out; a commit,
//! matched by a hash prefix only, opens the History tool on it; a run row
//! runs as the Run & Debug popup's Enter does and Alt+Enter debugs it
//! (`RunPopupDebug` in the panel's own `Goto` context): the popup's keys,
//! where the IDEs put Debug on Enter and Run on Shift+Enter; a snapshot
//! selects it in the Snapshots tool and shows it; a snippet inserts as
//! `weep/insert-live-template` does. A branch that starts with the query
//! leads the list, above "Found", as in the IDEs' All tab.

use super::*;
use crate::actions::RunPopupDebug;
use gpui::KeyBinding;
use weep_git::{Commit, RefRow, Repo};
use weep_history::Snapshot;
use weep_search::everywhere::{self as ev, Kind, Tier};

/// A row of run.json as Goto lists it.
#[derive(Clone, Debug)]
pub struct RunRow {
    pub name: String,
    /// The `"type"`: `command`, `cargo`, …
    pub kind: String,
    /// Among the Run & Debug popup's recents.
    pub recent: bool,
}

/// Alt+Enter on a run row debugs it, as in the Run & Debug popup (batch
/// 13). In the panel's own context, so nothing else hears it there.
pub fn bind_keys(cx: &mut App) {
    cx.bind_keys([KeyBinding::new("alt-enter", RunPopupDebug, Some("Goto"))]);
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum GitLoad {
    #[default]
    NotRead,
    Reading,
    Read,
}

impl GitLoad {
    fn reading_for(self, mode: GotoMode, query: &str) -> bool {
        self == Self::Reading
            && match mode {
                GotoMode::Git => true,
                GotoMode::Everything => ev::wanted(line_suffix(query.trim()).0),
                _ => false,
            }
    }
}

/// The Git kinds, read once per opening.
#[derive(Default)]
pub(super) struct GitObjects {
    load: GitLoad,
    refs: Vec<RefRow>,
    commits: Vec<Commit>,
}

/// A key that names a row across two lists, to keep the selection on it.
fn target_key(target: &GotoTarget) -> Option<String> {
    Some(match target {
        GotoTarget::File(p) => format!("f{}", p.display()),
        GotoTarget::Symbol { path, range } => format!("s{}:{range:?}", path.display()),
        GotoTarget::Run { name, .. } => format!("r{name}"),
        GotoTarget::Branch(name) => format!("b{name}"),
        GotoTarget::Commit { id, .. } => format!("c{id}"),
        GotoTarget::Snapshot(id) => format!("n{id}"),
        GotoTarget::Snippet(s) => format!("p{}", s.name()),
        GotoTarget::Pack { key, .. } => format!("k{key}"),
        _ => return None,
    })
}

/// A kind's rows with its best row's tier.
struct Group {
    kind: Kind,
    best: Tier,
    items: Vec<GotoItem>,
}

impl GotoPanel {
    /// The groups for a typed query in the Goto tab: those that lead the
    /// list (a branch starting with the query), and those after "Found".
    pub(super) fn kind_rows(&mut self, q: &str, cx: &mut Context<Self>) -> (Vec<Row>, Vec<Row>) {
        if !ev::wanted(q) {
            return (Vec::new(), Vec::new());
        }
        self.read_git(cx);
        let mut lead = Vec::new();
        let mut groups = Vec::new();
        groups.extend(self.run_group(q));
        if let Some(branches) = self.branch_group(q, ev::GROUP_ROWS) {
            if ev::branches_lead(branches.best) {
                lead.push(branches);
            } else {
                groups.push(branches);
            }
        }
        groups.extend(self.snapshot_group(q));
        groups.extend(self.snippet_group(q));
        groups.extend(self.commit_group(q, ev::GROUP_ROWS));
        let mut after = Self::grouped(groups);
        after.extend(self.pack_rows(q));
        (Self::grouped(lead), after)
    }

    /// The packs' groups before a query is typed: after the recent files,
    /// each group that asks for it (`GotoGroup::before_query`) under its
    /// header with its first items in its own order
    /// (`pack_shown::goto_before_query`, [`ev::GROUP_ROWS`]), as the kinds'
    /// groups show the rows of a query: no tier orders them, since none
    /// matched.
    pub(super) fn pack_rows_before_query(&self) -> Vec<Row> {
        let none = FuzzyMatch {
            score: 0,
            positions: Vec::new(),
        };
        let mut rows = Vec::new();
        for group in &self.sources.pack_groups {
            let shown = crate::pack_shown::goto_before_query(group);
            if shown.is_empty() {
                continue;
            }
            rows.push(Row::Header(group.title.clone().into()));
            for ix in shown {
                rows.push(Row::Item(Self::pack_item(&group.items[ix], &none)));
            }
        }
        rows
    }

    /// A pack's Goto item as a row, its matched chars marked.
    fn pack_item(it: &weep_pack::shown::GotoItem, m: &FuzzyMatch) -> GotoItem {
        let mut item = Self::item(
            it.text.clone(),
            m,
            GotoTarget::Pack {
                action: it.action.clone(),
                key: it.key.clone(),
                location: it.location.clone(),
            },
        );
        // A place shows its file's icon, as a file row does.
        item.icon = it.location.as_ref().map(|l| {
            crate::assets::file_icon(&l.path.file_name().unwrap_or_default().to_string_lossy())
        });
        item.detail = it.secondary.clone().map(Into::into);
        item
    }

    /// The packs' groups (`docs/plugins.md`, step 5), after WEEP's own,
    /// each under the header its pack gives, its items matched as the
    /// snapshots' are (`pack_shown::goto_matches`), at most
    /// [`ev::GROUP_ROWS`] each.
    fn pack_rows(&self, q: &str) -> Vec<Row> {
        let mut rows = Vec::new();
        for group in &self.sources.pack_groups {
            let found = crate::pack_shown::goto_matches(group, q, ev::GROUP_ROWS);
            if found.is_empty() {
                continue;
            }
            rows.push(Row::Header(group.title.clone().into()));
            for (ix, m) in found {
                rows.push(Row::Item(Self::pack_item(&group.items[ix], &m)));
            }
        }
        rows
    }

    /// `weep/goto/git`: the branches, then the commits; with no query the
    /// branches in their order and the newest commits.
    pub(super) fn git_rows(&mut self, q: &str, cx: &mut Context<Self>) -> Vec<Row> {
        self.read_git(cx);
        let mut rows = Vec::new();
        let groups = [
            self.branch_group(q, MAX_ROWS),
            self.commit_group(q, MAX_ROWS),
        ];
        for group in groups.into_iter().flatten() {
            rows.push(Row::Header(group.kind.header().into()));
            rows.extend(group.items.into_iter().map(Row::Item));
        }
        rows
    }

    /// The groups under their headers, in `ev::order_groups`'s order.
    fn grouped(groups: Vec<Group>) -> Vec<Row> {
        let order = ev::order_groups(&groups.iter().map(|g| (g.kind, g.best)).collect::<Vec<_>>());
        let mut groups = groups;
        let mut rows = Vec::new();
        for kind in order {
            let Some(ix) = groups.iter().position(|g| g.kind == kind) else {
                continue;
            };
            let group = groups.swap_remove(ix);
            rows.push(Row::Header(kind.header().into()));
            rows.extend(group.items.into_iter().map(Row::Item));
        }
        rows
    }

    /// Whether the Git kinds are being read (the list says so meanwhile).
    pub(super) fn git_reading(&self, cx: &App) -> bool {
        self.git
            .load
            .reading_for(self.mode, self.input.read(cx).text())
    }

    /// Reads the branches and the newest commits off the main thread, once.
    fn read_git(&mut self, cx: &mut Context<Self>) {
        let Some(repo) = self.sources.repo.clone() else {
            return;
        };
        if self.git.load != GitLoad::NotRead {
            return;
        }
        self.git.load = GitLoad::Reading;
        cx.spawn(async move |this, cx| {
            let (refs, commits) = cx.background_spawn(async move { read_git(&repo) }).await;
            let _ = this.update(cx, |this, cx| {
                let refresh = this.git_reading(cx);
                this.git = GitObjects {
                    load: GitLoad::Read,
                    refs,
                    commits,
                };
                if refresh {
                    this.refilter_keeping(cx);
                }
            });
        })
        .detach();
    }

    /// The list again, the selection kept on its row when it is still
    /// listed (the Git rows arrive while the user may be moving).
    fn refilter_keeping(&mut self, cx: &mut Context<Self>) {
        let key = match self.rows.get(self.selected) {
            Some(Row::Item(item)) => target_key(&item.target),
            _ => None,
        };
        let moved = self.item_indices().first() != Some(&self.selected);
        self.refilter(cx);
        if !moved {
            return;
        }
        let Some(key) = key else {
            return;
        };
        let at = self.rows.iter().position(
            |r| matches!(r, Row::Item(item) if target_key(&item.target).as_ref() == Some(&key)),
        );
        if let Some(ix) = at {
            self.select(ix, cx);
        }
    }

    fn run_group(&self, q: &str) -> Option<Group> {
        let mut best = Tier::Scattered;
        let rows: Vec<(i32, GotoItem)> = self
            .sources
            .runs
            .iter()
            .filter_map(|run| {
                let m = fuzzy_match(q, &run.name)?;
                best = best.max(ev::tier(q, &run.name)?);
                let mut item = Self::item(
                    run.name.clone(),
                    &m,
                    GotoTarget::Run {
                        name: run.name.clone(),
                        kind: run.kind.clone(),
                        debug: false,
                    },
                );
                item.icon = Some(crate::run_popup::kind_icon(&run.kind));
                // The popup's recents lead among equals.
                let score = m.score + if run.recent { 5 } else { 0 };
                item.score = score;
                Some((score, item))
            })
            .collect();
        (!rows.is_empty()).then(|| Group {
            kind: Kind::RunConfigurations,
            best,
            items: ev::best(rows, ev::GROUP_ROWS),
        })
    }

    fn branch_group(&self, q: &str, limit: usize) -> Option<Group> {
        let mut best = Tier::Scattered;
        let rows: Vec<(i32, GotoItem)> = self
            .git
            .refs
            .iter()
            .filter_map(|r| {
                let m = fuzzy_match(q, &r.name)?;
                if !q.is_empty() {
                    best = best.max(ev::tier(q, &r.name)?);
                }
                let mut item = Self::item(r.name.clone(), &m, GotoTarget::Branch(r.history_ref()));
                item.icon = Some("weep/git-branch");
                if r.current {
                    item.right = Some("current".into());
                }
                Some((m.score, item))
            })
            .collect();
        (!rows.is_empty()).then(|| Group {
            kind: Kind::Branches,
            best,
            items: ev::best(rows, limit),
        })
    }

    fn commit_group(&self, q: &str, limit: usize) -> Option<Group> {
        let mut best = Tier::Scattered;
        let mut rows: Vec<(i32, GotoItem)> = Vec::new();
        for (index, c) in self.git.commits.iter().enumerate() {
            let score = if q.is_empty() {
                0
            } else {
                let Some(m) = ev::commit_match(q, &c.id) else {
                    continue;
                };
                best = best.max(m.tier);
                m.score
            };
            let mut item = Self::item(
                c.summary.clone(),
                &FuzzyMatch {
                    score,
                    positions: Vec::new(),
                },
                GotoTarget::Commit {
                    id: c.id.clone(),
                    index,
                },
            );
            item.icon = Some("expui/toolwindows/commit");
            item.detail = Some(c.author.clone().into());
            item.right = Some(format!("{}  {}", c.short_id, weep_git::format_iso(&c.date)).into());
            rows.push((score, item));
            // The log is newest first: with no query the newest are enough.
            if q.is_empty() && rows.len() >= limit {
                break;
            }
        }
        (!rows.is_empty()).then(|| Group {
            kind: Kind::Commits,
            best,
            items: ev::best(rows, limit),
        })
    }

    fn snapshot_group(&self, q: &str) -> Option<Group> {
        let mut best = Tier::Scattered;
        let rows: Vec<(i32, GotoItem)> = self
            .sources
            .snapshots
            .iter()
            .filter_map(|s| {
                let title = snapshot_title(s);
                let time = weep_history::format_time(s.time, s.offset);
                let (m, tier) = ev::name_or_detail(q, &title, &time)?;
                best = best.max(tier);
                let mut item = Self::item(title, &m, GotoTarget::Snapshot(s.id.clone()));
                item.icon = Some("weep/snapshot");
                item.right = Some(time.into());
                Some((m.score, item))
            })
            .collect();
        (!rows.is_empty()).then(|| Group {
            kind: Kind::Snapshots,
            best,
            items: ev::best(rows, ev::GROUP_ROWS),
        })
    }

    fn snippet_group(&self, q: &str) -> Option<Group> {
        if !self.sources.has_editor {
            return None;
        }
        // A snippet's key is short, so letters scattered through it match
        // almost any query: only a key the query is, starts or holds as a
        // word makes a row here (the titled list keeps the fuzzy match).
        let items: Vec<GotoItem> = self
            .snippet_items(q)
            .into_iter()
            .filter(|i| ev::tier(q, &i.title).is_some_and(|t| t > Tier::Scattered))
            .collect();
        let best = items
            .iter()
            .filter_map(|i| ev::tier(q, &i.title))
            .max()
            .unwrap_or(Tier::Scattered);
        let rows: Vec<(i32, GotoItem)> = items.into_iter().map(|i| (i.score, i)).collect();
        (!rows.is_empty()).then(|| Group {
            kind: Kind::Snippets,
            best,
            items: ev::best(rows, ev::GROUP_ROWS),
        })
    }

    /// Alt+Enter: a run row under the debugger, as the Run & Debug popup's
    /// (a type WEEP can debug); nothing on another row.
    pub(super) fn debug_selected(
        &mut self,
        _: &RunPopupDebug,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(Row::Item(item)) = self.rows.get(self.selected) {
            if let GotoTarget::Run { name, kind, .. } = &item.target {
                if crate::run_popup::debuggable(kind) {
                    cx.emit(GotoEvent::Open {
                        target: GotoTarget::Run {
                            name: name.clone(),
                            kind: kind.clone(),
                            debug: true,
                        },
                        split: false,
                    });
                }
            }
        }
    }

    /// Whether the selected row is one of these kinds: nothing to preview,
    /// so the preview's box gives its room to the list (WEEP's own).
    pub(super) fn selected_is_kind(&self) -> bool {
        matches!(
            self.rows.get(self.selected),
            Some(Row::Item(GotoItem {
                target: GotoTarget::Run { .. }
                    | GotoTarget::Branch(_)
                    | GotoTarget::Commit { .. }
                    | GotoTarget::Snapshot(_)
                    | GotoTarget::Snippet(_)
                    | GotoTarget::Pack { location: None, .. },
                ..
            }))
        )
    }

    /// The tui skin's one-cell mark for these kinds.
    pub(super) fn kind_glyph(
        target: &GotoTarget,
        theme: &Theme,
    ) -> Option<(&'static str, gpui::Hsla)> {
        Some(match target {
            GotoTarget::Run { kind, .. } => crate::run_popup::RunPopup::tui_glyph(kind, theme),
            // The tui font has no `⎇` (toolbar.rs paints its own): a trunk with a branch leaving it.
            GotoTarget::Branch(_) => ("├", theme.text_secondary),
            GotoTarget::Commit { .. } => ("●", theme.text_tertiary),
            // `◶`: the tui font has `◶` and not `◷` (rule 3).
            GotoTarget::Snapshot(_) => ("◶", theme.text_secondary),
            _ => return None,
        })
    }
}

/// A snapshot's row title: its label (one WEEP took itself) or the files
/// it changed, as the Snapshots tool's first line.
fn snapshot_title(s: &Snapshot) -> String {
    weep_history::summary(s)
}

/// The branches and the newest commits of HEAD (off the main thread).
fn read_git(repo: &Repo) -> (Vec<RefRow>, Vec<Commit>) {
    let refs = repo.ref_rows().unwrap_or_else(|e| {
        eprintln!("weep: goto: {e:#}");
        Vec::new()
    });
    let commits = repo.history(None, ev::COMMIT_LIMIT).unwrap_or_default();
    (refs, commits)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn late_git_rows_only_refresh_a_list_that_still_needs_them() {
        use GotoMode::*;
        let load = GitLoad::Reading;
        assert!(load.reading_for(Git, ""));
        assert!(load.reading_for(Everything, "main"));
        assert!(load.reading_for(Everything, "other:25"));
        for query in ["", "  ", ":12", " :12:3 "] {
            assert!(!load.reading_for(Everything, query));
        }
        for mode in [Actions, Tools, Files, Symbols, TextSearch] {
            assert!(!load.reading_for(mode, "main"));
        }
        assert!(!GitLoad::Read.reading_for(Everything, "main"));
    }

    #[test]
    fn rows_keep_their_key_across_lists() {
        let a = GotoTarget::Commit {
            id: "abc".into(),
            index: 3,
        };
        let b = GotoTarget::Commit {
            id: "abc".into(),
            index: 7,
        };
        assert_eq!(target_key(&a), target_key(&b));
        assert_ne!(
            target_key(&GotoTarget::Branch("main".into())),
            target_key(&GotoTarget::Run {
                name: "main".into(),
                kind: "command".into(),
                debug: false
            })
        );
        assert_eq!(target_key(&GotoTarget::Action("x".into())), None);
    }
}
