//! A workspace's packs with code (`docs/plugins.md`, step 3; the plain
//! logic is `pack_host.rs`'): an instance of each, made when one of its
//! actions is first wanted (Goto's Actions list, a chord, rule 4), with the
//! workspace's root, `weep_toolchain::command` as its resolver and a wake
//! that pumps it on the main thread; its actions run on the active
//! document and their outcome made through the editors; its processes
//! stopped when the workspace closes.
//!
//! Step 5 (`weep:pack@0.2.0`): what a pack shows. A pack whose tool, status
//! items or code vision show here (`pack_shown::shows`, rule 4) is started
//! once the workspace's languages are known; its tools join the `+`
//! chooser as `Tool::Pack`, each a [`PackTool`] view asking for its model
//! when first drawn; its status items follow the active editor; its code
//! vision entries and gutter marks the active document (asked when it
//! becomes active, when it is saved, and 250 ms after its last edit, as the
//! servers' code lenses); its Goto group is asked once each time Goto opens; its settings
//! page when it starts, or when Settings opens. A pack's action says what
//! changed (`shown.changed`) through the wake, which asks again.

use super::{Tool, Workspace};
use crate::notifications::Level;
use crate::pack_host::RunPackAction;
use crate::pack_tool::PackTool;
use gpui::{Context, Entity, EntityId, SharedString, Window};
use weep_pack::shown::StatusItem;

/// A pack's status item.
#[derive(Clone, Debug)]
pub(super) struct PackStatus {
    pub item: StatusItem,
}

/// The packs started in this workspace, and what they show here.
#[derive(Default)]
pub(super) struct PackState {
    #[cfg(feature = "plugins")]
    live: live::Live,
    /// The pack tools offered here, each with its title and icon.
    pub(super) tools: Vec<(Tool, SharedString, &'static str)>,
    /// Each pack tool's view, by its index.
    pub(super) views: Vec<(u16, Entity<PackTool>)>,
    pub(super) status: Vec<PackStatus>,
    /// The active editor the packs last answered for.
    followed: Option<Option<EntityId>>,
    /// Counts edits: the code vision asked after one only if no other came
    /// in the meantime.
    edits: u64,
}

impl Workspace {
    /// A pack tool's view.
    pub(super) fn pack_tool_view(&self, ix: u16) -> Option<&Entity<PackTool>> {
        self.packs
            .views
            .iter()
            .find(|(i, _)| *i == ix)
            .map(|(_, v)| v)
    }

    /// The pack tools offered here, for the chooser and Goto's Tools.
    pub(super) fn offered_pack_tools(&self) -> Vec<Tool> {
        self.packs.tools.iter().map(|(t, _, _)| *t).collect()
    }

    /// The packs' status items, in the order the user enabled the packs.
    pub(super) fn pack_status_items(&self) -> &[PackStatus] {
        &self.packs.status
    }

    /// A pack's location opened in the active split, the caret at its
    /// line and column (from 1).
    pub(super) fn open_pack_location(
        &mut self,
        at: weep_pack::shown::Location,
        cx: &mut Context<Self>,
    ) {
        self.open_path(at.path.clone(), false, cx);
        if let Some(editor) = self.active_editor().cloned() {
            editor.update(cx, |e, cx| {
                let buffer = &e.document.read(cx).buffer;
                let rows = buffer.line_count();
                let row = (at.line as usize)
                    .saturating_sub(1)
                    .min(rows.saturating_sub(1));
                let start = buffer.line_to_char(row);
                let len = buffer.line(row).chars().count();
                let col = (at.column as usize).saturating_sub(1).min(len);
                e.select_range(start + col..start + col, cx);
            });
        }
    }

    /// An editor's text changed: the packs' code vision and gutter marks
    /// of the active document are asked again once the edits settle, 250
    /// ms after the last (the servers' code lenses' wait,
    /// `request_code_vision`).
    pub(super) fn pack_edited(
        &mut self,
        editor: &Entity<crate::editor::EditorView>,
        cx: &mut Context<Self>,
    ) {
        let any = crate::pack_host::code_packs()
            .iter()
            .any(|p| p.parts.contains(&weep_pack::CodePart::CodeVision));
        if !any || self.active_editor() != Some(editor) {
            return;
        }
        self.packs.edits += 1;
        let edits = self.packs.edits;
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(std::time::Duration::from_millis(250))
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.packs.edits == edits {
                    this.packs_shown_changed(false, false, true, cx);
                }
            });
        })
        .detach();
    }

    /// A click on a pack's gutter mark: its action, its key chosen.
    pub(super) fn pack_mark_clicked(
        &mut self,
        mark: crate::annotations::PackMark,
        cx: &mut Context<Self>,
    ) {
        if let Some(action) = mark.action {
            self.run_pack_action_with(&action, Some(mark.key), cx);
        }
    }

    /// Every frame: when another editor became active, the packs answer
    /// again for it (status items, code vision, the tools shown).
    pub(super) fn packs_follow_editor(&mut self, cx: &mut Context<Self>) {
        let now = self.active_editor().map(|e| e.entity_id());
        if self.packs.followed == Some(now) {
            return;
        }
        self.packs.followed = Some(now);
        self.packs_shown_changed(true, true, true, cx);
    }
}

#[cfg(feature = "plugins")]
mod live {
    use std::collections::HashMap;

    #[derive(Default)]
    pub(super) struct Live {
        /// Each pack asked for so far: started, or why it could not be.
        pub packs: HashMap<String, Result<weep_plugin::Pack, String>>,
        /// Where a pack's processes' news is sent, by the pack's id; the
        /// task reading it pumps that pack.
        pub wake: Option<futures::channel::mpsc::UnboundedSender<String>>,
    }
}

impl Workspace {
    /// A chord bound to `<pack>:<action>` (`keymap.rs`).
    pub(super) fn run_pack_action_bound(
        &mut self,
        action: &RunPackAction,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.run_pack_action(&action.id.clone(), cx);
    }

    /// The workspace closed: every pack's processes killed, each group
    /// whole.
    pub(super) fn stop_packs(&mut self) {
        #[cfg(feature = "plugins")]
        for pack in self.packs.live.packs.values_mut().flatten() {
            pack.stop_processes();
        }
    }

    /// Goto's pack rows for this opening: `None` until the Actions list is
    /// shown (`now`), unless no pack has actions to ask about.
    pub(super) fn goto_pack_actions(
        &mut self,
        now: bool,
        cx: &mut Context<Self>,
    ) -> Option<Vec<(String, String)>> {
        let any = crate::pack_host::code_packs()
            .iter()
            .any(|p| p.parts.contains(&weep_pack::CodePart::Actions));
        if !any {
            return Some(Vec::new());
        }
        now.then(|| self.pack_actions_offered(cx))
    }
}

#[cfg(not(feature = "plugins"))]
impl Workspace {
    /// Without the host there is nothing behind the seams of a pack's.
    pub(super) fn pack_seams_present(&mut self, _: &mut Context<Self>) {}

    pub(super) fn leave_pack_seams(&mut self, _: &mut Context<Self>) {}

    /// Without the host no pack with code loads, so there is none to ask.
    pub(super) fn pack_actions_offered(&mut self, _: &mut Context<Self>) -> Vec<(String, String)> {
        Vec::new()
    }

    pub(super) fn packs_shown_changed(&mut self, _: bool, _: bool, _: bool, _: &mut Context<Self>) {
    }

    pub(super) fn pack_goto_groups(
        &mut self,
        _: &mut Context<Self>,
    ) -> Vec<weep_pack::shown::GotoGroup> {
        Vec::new()
    }

    pub(super) fn load_pack_pages(&mut self, _: &mut Context<Self>) {}

    pub(super) fn pack_saved(&mut self, _: &mut Context<Self>) {}

    pub(super) fn run_pack_action(&mut self, id: &str, cx: &mut Context<Self>) {
        self.run_pack_action_with(id, None, cx);
    }

    pub(super) fn run_pack_action_with(
        &mut self,
        id: &str,
        _: Option<String>,
        cx: &mut Context<Self>,
    ) {
        self.notify(
            Level::Error,
            format!("{id} cannot run"),
            Some("this build of WEEP runs no pack code".to_string()),
            cx,
        );
    }
}

#[cfg(feature = "plugins")]
mod host {
    use super::*;
    use crate::editor::EditorView;
    use crate::pack_host::{code_pack, CodePack, Reported, Step};
    use crate::pack_shown::{self, Activation};
    use crate::pack_tool::PackToolEvent;
    use futures::StreamExt;
    use gpui::{App, AppContext, Entity, Global};
    use std::path::{Path, PathBuf};
    use std::sync::Arc;
    use weep_pack::CodePart;
    use weep_plugin::{Context as Call, Document, Outcome, Pack, PackHost, Setup};

    /// The process's one host, made on first need, and what was said.
    #[derive(Default)]
    struct Host {
        host: Option<Result<Arc<PackHost>, String>>,
        reported: Reported,
        /// Each pack whose parts are behind the seams (runners, build
        /// tool, manifest help): one instance a process, the workspaces
        /// using it; or why it could not be put there.
        seams: std::collections::HashMap<String, Result<Seam, String>>,
    }

    struct Seam {
        registered: weep_plugin::seams::Registered,
        users: Vec<gpui::EntityId>,
    }

    impl Global for Host {}

    fn host(cx: &mut App) -> Result<Arc<PackHost>, String> {
        if cx.try_global::<Host>().is_none() {
            cx.set_global(Host::default());
        }
        let global = cx.global_mut::<Host>();
        global
            .host
            .get_or_insert_with(|| {
                let cache = crate::pack_host::cache_dir(|k| std::env::var_os(k));
                PackHost::new(cache).map(Arc::new)
            })
            .clone()
    }

    /// Whether a failure that restarted `pack` is said now: once a session.
    fn first_report(pack: &str, before: u32, after: u32, cx: &mut App) -> bool {
        if cx.try_global::<Host>().is_none() {
            cx.set_global(Host::default());
        }
        cx.global_mut::<Host>().reported.first(pack, before, after)
    }

    impl Workspace {
        /// The languages present changed: each pack with parts behind the
        /// seams whose languages have a file here is started (once a
        /// process) and registered, its runners as `<id>:<dialect>`, its
        /// build tool and help by the name its rows give (rule 4: not
        /// before a file of its language is here).
        pub(in crate::workspace) fn pack_seams_present(&mut self, cx: &mut Context<Self>) {
            let me = cx.entity_id();
            for code in crate::pack_host::code_packs() {
                if !code.has_seams() || !code.languages.iter().any(|l| self.present.has_language(l))
                {
                    continue;
                }
                if cx.try_global::<Host>().is_none() {
                    cx.set_global(Host::default());
                }
                match cx.global_mut::<Host>().seams.get_mut(&code.id) {
                    Some(Ok(seam)) => {
                        if !seam.users.contains(&me) {
                            seam.users.push(me);
                        }
                        continue;
                    }
                    Some(Err(_)) => continue,
                    None => {}
                }
                let seam = self.start_seam(code, cx).map(|registered| Seam {
                    registered,
                    users: vec![me],
                });
                if let Err(e) = &seam {
                    eprintln!("weep: the pack {}'s parts cannot be used: {e}", code.id);
                    self.notify(
                        Level::Error,
                        format!("{} cannot start", code.name),
                        Some(e.clone()),
                        cx,
                    );
                }
                cx.global_mut::<Host>().seams.insert(code.id.clone(), seam);
            }
            self.pack_parts_present(cx);
        }

        /// The languages present changed: each pack whose tool, status
        /// items or code vision show here is started, its tools offered
        /// (rule 4: not before a file of its languages is here).
        fn pack_parts_present(&mut self, cx: &mut Context<Self>) {
            let mut any = false;
            for code in crate::pack_host::code_packs() {
                let shows = [CodePart::Tool, CodePart::Status, CodePart::CodeVision]
                    .into_iter()
                    .any(|part| pack_shown::shows(code, part, |l| self.present.has_language(l)));
                if shows && self.pack(code, cx).is_some() {
                    any = true;
                }
            }
            self.offer_pack_tools(cx);
            if any {
                self.packs_shown_changed(false, true, true, cx);
            }
        }

        /// The tools of the started packs that show here, each with a view.
        fn offer_pack_tools(&mut self, cx: &mut Context<Self>) {
            let mut tools = Vec::new();
            for code in crate::pack_host::code_packs() {
                if !pack_shown::shows(code, CodePart::Tool, |l| self.present.has_language(l)) {
                    continue;
                }
                let Some(Ok(pack)) = self.packs.live.packs.get(&code.id) else {
                    continue;
                };
                for t in pack.tools() {
                    let ix = pack_shown::tool_index(&code.id, &t.id);
                    tools.push((ix, t.title.clone(), t.icon));
                }
            }
            self.packs.tools = tools
                .iter()
                .map(|(ix, title, icon)| {
                    (
                        Tool::Pack(*ix),
                        SharedString::from(title.clone()),
                        pack_shown::tool_icon(*icon),
                    )
                })
                .collect();
            for (ix, title, icon) in tools {
                if self.pack_tool_view(ix).is_some() {
                    continue;
                }
                let view = cx.new(|cx| PackTool::new(title, icon, cx));
                cx.subscribe(&view, move |this, _, event: &PackToolEvent, cx| {
                    this.on_pack_tool_event(ix, event.clone(), cx)
                })
                .detach();
                self.packs.views.push((ix, view));
            }
        }

        fn on_pack_tool_event(&mut self, ix: u16, event: PackToolEvent, cx: &mut Context<Self>) {
            match event {
                PackToolEvent::Want => self.refresh_pack_tool(ix, cx),
                PackToolEvent::Activate(Activation::Run(action, key)) => {
                    self.run_pack_action_with(&action, Some(key).filter(|k| !k.is_empty()), cx)
                }
                PackToolEvent::Activate(Activation::Open(at)) => self.open_pack_location(at, cx),
                PackToolEvent::Activate(_) => {}
            }
        }

        /// Asks tool `ix`'s pack for its model and hands it to the view.
        fn refresh_pack_tool(&mut self, ix: u16, cx: &mut Context<Self>) {
            let Some((pack_id, tool_id)) = pack_shown::tool_at(ix) else {
                return;
            };
            let Some(view) = self.pack_tool_view(ix).cloned() else {
                return;
            };
            let Some(code) = code_pack(&pack_id) else {
                return;
            };
            let (call, _) = self.pack_call_for(code, cx);
            let Some(pack) = self.pack(code, cx) else {
                return;
            };
            let before = pack.restarts();
            let model = pack.tool_model(&tool_id, &call);
            let after = pack.restarts();
            if let Err(e) = &model {
                self.pack_failed(
                    code,
                    format!("{}: its tool", code.name),
                    e.clone(),
                    (before, after),
                    cx,
                );
            }
            view.update(cx, |v, cx| v.set_model(model, cx));
        }

        /// Asks the started packs again for what they show here: their
        /// tools' models (those shown once), status items, the active
        /// document's code vision.
        pub(in crate::workspace) fn packs_shown_changed(
            &mut self,
            tools: bool,
            status: bool,
            vision: bool,
            cx: &mut Context<Self>,
        ) {
            if tools {
                let shown: Vec<u16> = self
                    .packs
                    .views
                    .iter()
                    .filter(|(_, v)| v.read(cx).asked())
                    .map(|(ix, _)| *ix)
                    .collect();
                for ix in shown {
                    self.refresh_pack_tool(ix, cx);
                }
            }
            if status {
                self.refresh_pack_status(cx);
            }
            if vision {
                self.refresh_pack_vision(cx);
            }
        }

        /// The status items of each started pack that shows them here.
        fn refresh_pack_status(&mut self, cx: &mut Context<Self>) {
            let mut items = Vec::new();
            for code in crate::pack_host::code_packs() {
                if !pack_shown::shows(code, CodePart::Status, |l| self.present.has_language(l))
                    || !matches!(self.packs.live.packs.get(&code.id), Some(Ok(_)))
                {
                    continue;
                }
                let (call, _) = self.pack_call_for(code, cx);
                let Some(Ok(pack)) = self.packs.live.packs.get_mut(&code.id) else {
                    continue;
                };
                let before = pack.restarts();
                let answer = pack.status(&call);
                let after = pack.restarts();
                match answer {
                    Ok(answer) => {
                        items.extend(answer.into_iter().map(|item| super::PackStatus { item }))
                    }
                    Err(e) => self.pack_failed(
                        code,
                        format!("{}: its status", code.name),
                        e,
                        (before, after),
                        cx,
                    ),
                }
            }
            self.packs.status = items;
            cx.notify();
        }

        /// The active document's code vision entries and gutter marks from
        /// each started pack that shows them here.
        fn refresh_pack_vision(&mut self, cx: &mut Context<Self>) {
            let Some(editor) = self.active_editor().cloned() else {
                return;
            };
            let doc = editor.read(cx).document.clone();
            for code in crate::pack_host::code_packs() {
                if !pack_shown::shows(code, CodePart::CodeVision, |l| self.present.has_language(l))
                    || !matches!(self.packs.live.packs.get(&code.id), Some(Ok(_)))
                {
                    continue;
                }
                let (call, _) = self.pack_call_for(code, cx);
                if call.document.is_none() {
                    continue;
                }
                let version = doc.read(cx).buffer.version();
                let Some(Ok(pack)) = self.packs.live.packs.get_mut(&code.id) else {
                    continue;
                };
                let before = pack.restarts();
                let answer = pack.code_vision(&call);
                let after = pack.restarts();
                match answer {
                    Ok(entries) => doc.update(cx, |d, cx| {
                        d.set_pack_vision(&code.id, version, entries, cx)
                    }),
                    Err(e) => {
                        self.pack_failed(
                            code,
                            format!("{}: its code vision", code.name),
                            e,
                            (before, after),
                            cx,
                        );
                        continue;
                    }
                }
                // The slot's other half: its gutter marks.
                let Some(Ok(pack)) = self.packs.live.packs.get_mut(&code.id) else {
                    continue;
                };
                let before = pack.restarts();
                let answer = pack.code_marks(&call);
                let after = pack.restarts();
                match answer {
                    Ok(marks) => {
                        doc.update(cx, |d, cx| d.set_pack_marks(&code.id, version, marks, cx))
                    }
                    Err(e) => self.pack_failed(
                        code,
                        format!("{}: its gutter marks", code.name),
                        e,
                        (before, after),
                        cx,
                    ),
                }
            }
        }

        /// A document was saved: the packs' code vision is asked again.
        pub(in crate::workspace) fn pack_saved(&mut self, cx: &mut Context<Self>) {
            self.refresh_pack_vision(cx);
        }

        /// Goto opened: each pack with a Goto group that shows here is
        /// asked for it once.
        pub(in crate::workspace) fn pack_goto_groups(
            &mut self,
            cx: &mut Context<Self>,
        ) -> Vec<weep_pack::shown::GotoGroup> {
            let mut groups = Vec::new();
            for code in crate::pack_host::code_packs() {
                if !pack_shown::shows(code, CodePart::Goto, |l| self.present.has_language(l)) {
                    continue;
                }
                let (call, _) = self.pack_call_for(code, cx);
                let Some(pack) = self.pack(code, cx) else {
                    continue;
                };
                let before = pack.restarts();
                let answer = pack.goto_group(&call);
                let after = pack.restarts();
                match answer {
                    Ok(group) if !group.items.is_empty() => groups.push(group),
                    Ok(_) => {}
                    Err(e) => self.pack_failed(
                        code,
                        format!("{}: its Goto group", code.name),
                        e,
                        (before, after),
                        cx,
                    ),
                }
            }
            groups
        }

        /// Settings opened: each pack with a settings page is started, so
        /// its page shows (a pack's page is asked when it starts).
        pub(in crate::workspace) fn load_pack_pages(&mut self, cx: &mut Context<Self>) {
            for code in crate::pack_host::code_packs() {
                if code.parts.contains(&CodePart::Settings) {
                    self.pack(code, cx);
                }
            }
        }

        /// The pack's own settings, as its calls read them: the
        /// workspace's over the user's, else its page's default.
        fn pack_settings(&self, code: &CodePack, cx: &App) -> Vec<(String, serde_json::Value)> {
            let Some(page) = pack_shown::page(&code.id) else {
                return Vec::new();
            };
            let workspace = |k: &str| crate::settings::workspace_value(cx, &self.root, k).cloned();
            let user = |k: &str| {
                cx.global::<crate::settings::AppSettings>()
                    .settings
                    .get(k)
                    .cloned()
            };
            weep_pack::shown::values(&code.id, &page, &[&workspace, &user])
        }

        /// [`Self::pack_call`] with the pack's settings.
        fn pack_call_for(&self, code: &CodePack, cx: &App) -> (Call, Option<Entity<EditorView>>) {
            let (mut call, active) = self.pack_call(cx);
            call.settings = self.pack_settings(code, cx);
            (call, active)
        }

        /// A process-wide instance of `code` behind the seams; it holds no
        /// workspace's roots (the seams hand it the texts it reads).
        fn start_seam(
            &mut self,
            code: &CodePack,
            cx: &mut Context<Self>,
        ) -> Result<weep_plugin::seams::Registered, String> {
            let host = host(cx)?;
            let bytes = std::fs::read(&code.component)
                .map_err(|e| format!("{}: {e}", code.component.display()))?;
            let setup = Setup {
                capabilities: code.capabilities.clone(),
                data_dir: code.data_dir.clone(),
                ..Setup::new(&code.id)
            };
            let pack = host.load(&bytes, setup)?;
            let mut problems = weep_pack::part_problems(&code.parts, &pack.parts());
            problems.extend(weep_pack::code_problems(
                &code.id,
                &code.rows,
                pack.dialects(),
                pack.has_build_tool(),
            ));
            if !problems.is_empty() {
                return Err(problems.join("; "));
            }
            let rows: Vec<weep_plugin::seams::BuildToolRow> = code
                .build_tools
                .iter()
                .map(|t| weep_plugin::seams::BuildToolRow {
                    name: t.name.clone(),
                    title: t.title.clone(),
                    manifests: t.manifests.clone(),
                })
                .collect();
            let shared: weep_plugin::seams::Shared = Arc::new(std::sync::Mutex::new(pack));
            weep_plugin::seams::register(&shared, &rows)
        }

        /// The workspace closed: it no longer uses the packs behind the
        /// seams; one no workspace uses is taken away and its instance
        /// dropped (its processes with it).
        pub(in crate::workspace) fn leave_pack_seams(&mut self, cx: &mut Context<Self>) {
            let me = cx.entity_id();
            if !cx.has_global::<Host>() {
                return;
            }
            cx.global_mut::<Host>().seams.retain(|_, seam| {
                let Ok(seam) = seam else { return true };
                seam.users.retain(|u| *u != me);
                if seam.users.is_empty() {
                    seam.registered.unregister();
                    false
                } else {
                    true
                }
            });
        }

        /// The editors' open files, each once (the active one first): what
        /// a pack reads as they are held and writes through.
        fn open_editors(&self, cx: &App) -> Vec<(PathBuf, Entity<EditorView>)> {
            let mut out: Vec<(PathBuf, Entity<EditorView>)> = Vec::new();
            let tabs = self.active_editor().into_iter().cloned().chain(
                self.every_tab()
                    .filter_map(|t| t.editor())
                    .cloned()
                    .collect::<Vec<_>>(),
            );
            for editor in tabs {
                if let Some(path) = editor.read(cx).path(cx) {
                    if !out.iter().any(|(p, _)| *p == path) {
                        out.push((path, editor));
                    }
                }
            }
            out
        }

        /// What a call runs against: the active editor's document, the
        /// other open ones.
        fn pack_call(&self, cx: &App) -> (Call, Option<Entity<EditorView>>) {
            let active = self
                .active_editor()
                .cloned()
                .filter(|e| e.read(cx).path(cx).is_some());
            let text = |e: &Entity<EditorView>| e.read(cx).document.read(cx).buffer.text();
            let mut call = Call::default();
            for (path, editor) in self.open_editors(cx) {
                let doc = Document {
                    text: text(&editor),
                    path,
                };
                if active.as_ref() == Some(&editor) {
                    call.document = Some(doc);
                } else {
                    call.open.push(doc);
                }
            }
            (call, active)
        }

        /// The wake handed to a pack: its id sent to the task that pumps
        /// it, which is started with the first pack.
        fn pack_wake(&mut self, id: &str, cx: &mut Context<Self>) -> Arc<weep_plugin::Wake> {
            let sender = match &self.packs.live.wake {
                Some(sender) => sender.clone(),
                None => {
                    let (sender, mut receiver) = futures::channel::mpsc::unbounded::<String>();
                    cx.spawn(async move |this, cx| {
                        while let Some(id) = receiver.next().await {
                            if this.update(cx, |w, cx| w.pump_pack(&id, cx)).is_err() {
                                break;
                            }
                        }
                    })
                    .detach();
                    self.packs.live.wake = Some(sender.clone());
                    sender
                }
            };
            let id = id.to_string();
            Arc::new(move || {
                let _ = sender.unbounded_send(id.clone());
            })
        }

        fn start_pack(&mut self, code: &CodePack, cx: &mut Context<Self>) -> Result<Pack, String> {
            let host = host(cx)?;
            let bytes = std::fs::read(&code.component)
                .map_err(|e| format!("{}: {e}", code.component.display()))?;
            let setup = Setup {
                capabilities: code.capabilities.clone(),
                roots: vec![self.root.clone()],
                data_dir: code.data_dir.clone(),
                // The host sets the folder and the pipes.
                resolver: Arc::new(|program: &str, args: &[String], dir: &Path| {
                    Ok(weep_toolchain::command(program, args, dir))
                }),
                wake: Some(self.pack_wake(&code.id, cx)),
                ..Setup::new(&code.id)
            };
            let pack = host.load(&bytes, setup)?;
            let problems = weep_pack::part_problems(&code.parts, &pack.parts());
            if !problems.is_empty() {
                return Err(problems.join("; "));
            }
            Ok(pack)
        }

        /// The pack `code`'s instance, started on first need; a pack that
        /// cannot start is said once and not tried again this session.
        fn pack(&mut self, code: &CodePack, cx: &mut Context<Self>) -> Option<&mut Pack> {
            if !self.packs.live.packs.contains_key(&code.id) {
                let started = self.start_pack(code, cx);
                if let Err(e) = &started {
                    eprintln!("weep: the pack {} cannot start: {e}", code.id);
                    self.notify(
                        Level::Error,
                        format!("{} cannot start", code.name),
                        Some(e.clone()),
                        cx,
                    );
                }
                self.packs.live.packs.insert(code.id.clone(), started);
                self.pack_started(code, cx);
            }
            self.packs.live.packs.get_mut(&code.id)?.as_mut().ok()
        }

        /// A pack just started: its settings page kept for the run.
        fn pack_started(&mut self, code: &CodePack, cx: &mut Context<Self>) {
            if !code.parts.contains(&CodePart::Settings) || pack_shown::page(&code.id).is_some() {
                return;
            }
            let Some(Ok(pack)) = self.packs.live.packs.get_mut(&code.id) else {
                return;
            };
            let before = pack.restarts();
            let page = pack.settings_page();
            let after = pack.restarts();
            match page {
                Ok(page) => {
                    // The Settings tool's scopes read it from their next frame.
                    if pack_shown::keep_page(&code.id, &code.name, page) {
                        cx.refresh_windows();
                    }
                }
                Err(e) => self.pack_failed(
                    code,
                    format!("{}: its settings page", code.name),
                    e,
                    (before, after),
                    cx,
                ),
            }
        }

        /// A failure of a call: an overrun or a trap (the instance was
        /// started again) said once a session per pack, any other each
        /// time.
        fn pack_failed(
            &mut self,
            code: &CodePack,
            title: String,
            error: String,
            restarts: (u32, u32),
            cx: &mut Context<Self>,
        ) {
            eprintln!("weep: {title}: {error}");
            if restarts.1 > restarts.0 {
                if first_report(&code.id, restarts.0, restarts.1, cx) {
                    self.notify(
                        Level::Error,
                        format!("{} stopped", code.name),
                        Some(error),
                        cx,
                    );
                }
            } else {
                self.notify(Level::Error, title, Some(error), cx);
            }
        }

        /// Goto's Actions rows of every pack with actions, each asked its
        /// check once for this opening.
        pub(in crate::workspace) fn pack_actions_offered(
            &mut self,
            cx: &mut Context<Self>,
        ) -> Vec<(String, String)> {
            let (call, _) = self.pack_call(cx);
            let mut rows = Vec::new();
            for code in crate::pack_host::code_packs() {
                if !code.parts.contains(&weep_pack::CodePart::Actions) {
                    continue;
                }
                let Some(pack) = self.pack(code, cx) else {
                    continue;
                };
                let before = pack.restarts();
                let actions: Vec<(String, String)> = pack
                    .actions()
                    .iter()
                    .map(|a| (a.id.clone(), a.name.clone()))
                    .collect();
                rows.extend(crate::pack_host::offered(&actions, |id| {
                    pack.check(id, &call)
                }));
                let after = pack.restarts();
                if after > before {
                    self.pack_failed(
                        code,
                        format!("{}: a check", code.name),
                        "the pack ran past its time limit or stopped".to_string(),
                        (before, after),
                        cx,
                    );
                }
            }
            rows
        }

        pub(in crate::workspace) fn run_pack_action(&mut self, id: &str, cx: &mut Context<Self>) {
            self.run_pack_action_with(id, None, cx);
        }

        /// Runs `<pack>:<action>` on the active document and makes what
        /// it changed; `chosen` is the key of the row, item or entry that
        /// asked for it (`shown.chosen`).
        pub(in crate::workspace) fn run_pack_action_with(
            &mut self,
            id: &str,
            chosen: Option<String>,
            cx: &mut Context<Self>,
        ) {
            let Some(code) = crate::pack_host::split_action(id).and_then(|(p, _)| code_pack(p))
            else {
                self.notify(
                    Level::Error,
                    format!("{id} is not an action of an enabled pack"),
                    None,
                    cx,
                );
                return;
            };
            let (mut call, active) = self.pack_call_for(code, cx);
            call.chosen = chosen;
            let len = call.document.as_ref().map(|d| d.text.chars().count());
            let Some(pack) = self.pack(code, cx) else {
                return;
            };
            let before = pack.restarts();
            let result = pack.run(id, call);
            let after = pack.restarts();
            let title = pack
                .actions()
                .iter()
                .find(|a| a.id == id)
                .map_or_else(|| id.to_string(), |a| a.name.clone());
            match result {
                Ok(outcome) => self.apply_pack_outcome(code, outcome, active, len, cx),
                Err(e) => self.pack_failed(
                    code,
                    format!("{}: {title}", code.name),
                    e,
                    (before, after),
                    cx,
                ),
            }
        }

        /// A process of `id` has news: its actions resumed, their outcomes
        /// made.
        fn pump_pack(&mut self, id: &str, cx: &mut Context<Self>) {
            let Some(code) = code_pack(id) else { return };
            let Some(Ok(_)) = self.packs.live.packs.get(id) else {
                return;
            };
            let (call, active) = self.pack_call_for(code, cx);
            let len = call.document.as_ref().map(|d| d.text.chars().count());
            let Some(Ok(pack)) = self.packs.live.packs.get_mut(id) else {
                return;
            };
            let before = pack.restarts();
            let results = pack.pump(&call);
            let after = pack.restarts();
            // What its actions said changed (`shown.changed`): asked again.
            let changed = pack.take_changed();
            for (action, result) in results {
                match result {
                    Ok(outcome) => self.apply_pack_outcome(code, outcome, active.clone(), len, cx),
                    Err(e) => self.pack_failed(
                        code,
                        format!("{}: {action}", code.name),
                        e,
                        (before, after),
                        cx,
                    ),
                }
            }
            if !changed.is_empty() {
                use weep_pack::shown::Surface;
                let has = |s| changed.contains(&s);
                self.packs_shown_changed(
                    has(Surface::Tool),
                    has(Surface::Status),
                    has(Surface::CodeVision),
                    cx,
                );
            }
        }

        /// An outcome made: the document's edits through `active` as one
        /// undo step, open files through their editors, notices as toasts.
        fn apply_pack_outcome(
            &mut self,
            code: &CodePack,
            outcome: Outcome,
            active: Option<Entity<EditorView>>,
            len: Option<usize>,
            cx: &mut Context<Self>,
        ) {
            let editors = self.open_editors(cx);
            let open_text = |path: &Path| {
                let (_, e) = editors.iter().find(|(p, _)| p == path)?;
                Some(e.read(cx).document.read(cx).buffer.text())
            };
            let edits = outcome
                .edits
                .into_iter()
                .map(|e| (e.range, e.text))
                .collect();
            let steps = crate::pack_host::steps(
                &code.name,
                edits,
                len.filter(|_| active.is_some()),
                outcome.open_writes,
                outcome.notices,
                outcome.errors,
                open_text,
            );
            for step in steps {
                match step {
                    Step::EditDocument(edits) => {
                        if let Some(editor) = &active {
                            editor.update(cx, |e, cx| e.replace_ranges_in_place(edits, cx));
                        }
                    }
                    Step::EditOpen(path, edits) => {
                        if let Some((_, editor)) = editors.iter().find(|(p, _)| *p == path) {
                            editor.update(cx, |e, cx| e.replace_ranges_in_place(edits, cx));
                        }
                    }
                    Step::Notify(level, title, message) => self.notify(level, title, message, cx),
                }
            }
        }
    }
}
