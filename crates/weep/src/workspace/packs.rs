//! A workspace's packs with code (`docs/plugins.md`, step 3; the plain
//! logic is `pack_host.rs`'): an instance of each, made when one of its
//! actions is first wanted (Goto's Actions list, a chord, rule 4), with the
//! workspace's root, `weep_toolchain::command` as its resolver and a wake
//! that pumps it on the main thread; its actions run on the active
//! document and their outcome made through the editors; its processes
//! stopped when the workspace closes.

use super::Workspace;
use crate::notifications::Level;
use crate::pack_host::RunPackAction;
use gpui::{Context, Window};

/// The packs started in this workspace.
#[derive(Default)]
pub(super) struct PackState {
    #[cfg(feature = "plugins")]
    live: live::Live,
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

    pub(super) fn run_pack_action(&mut self, id: &str, cx: &mut Context<Self>) {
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
    use futures::StreamExt;
    use gpui::{App, Entity, Global};
    use std::path::{Path, PathBuf};
    use std::sync::Arc;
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
            }
            self.packs.live.packs.get_mut(&code.id)?.as_mut().ok()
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

        /// Runs `<pack>:<action>` on the active document and makes what
        /// it changed.
        pub(in crate::workspace) fn run_pack_action(&mut self, id: &str, cx: &mut Context<Self>) {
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
            let (call, active) = self.pack_call(cx);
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
            let (call, active) = self.pack_call(cx);
            let len = call.document.as_ref().map(|d| d.text.chars().count());
            let Some(Ok(pack)) = self.packs.live.packs.get_mut(id) else {
                return;
            };
            let before = pack.restarts();
            let results = pack.pump(&call);
            let after = pack.restarts();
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
