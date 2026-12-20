//! What a pack's imports reach while one of its calls runs, each behind
//! its capability. Changes are collected in the [`Call`] and made only by
//! [`commit`], once an action returned `ok`.

use crate::bindings::weep::pack0_1_0::{data, document, notify, processes, types, workspace};
use crate::bindings::weep::pack0_2_0::{settings, shown, types as types2};
use crate::confine::{confine, inside};
use crate::process::{self, Processes};
use crate::{Context, Document, Edit, Outcome, Setup};
use std::collections::BTreeMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use wasmtime::{StoreLimits, StoreLimitsBuilder};
use weep_pack::Capabilities;

/// The largest text a pack reads or writes in one piece.
pub const MAX_TEXT: usize = 8 * 1024 * 1024;
/// Messages kept from one call, and their length.
const MAX_NOTICES: usize = 16;
const MAX_NOTICE: usize = 4096;
/// Entries one `list` hands back.
const MAX_ENTRIES: usize = 10_000;

/// What kind of call runs: only an action changes anything or starts a
/// process.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Kind {
    /// An action's `run` or `resume`, by its id in the pack.
    Action(String),
    /// A check, a dialect's reader, a project read, manifest help.
    Query,
}

/// One call while it runs.
pub struct Call {
    pub kind: Kind,
    pub context: Context,
    /// Each file's text when the call first read or changed it: a change is
    /// written only over the bytes it was made from.
    seen: BTreeMap<PathBuf, String>,
    pub edits: Vec<Edit>,
    /// Workspace files' new text, by resolved path.
    writes: Vec<(PathBuf, String)>,
    /// The data folder's files' new text.
    data: Vec<(PathBuf, String)>,
}

impl Call {
    pub fn new(kind: Kind, context: Context) -> Call {
        Call {
            kind,
            context,
            seen: BTreeMap::new(),
            edits: Vec::new(),
            writes: Vec::new(),
            data: Vec::new(),
        }
    }

    fn action(&self) -> Result<&str, String> {
        match &self.kind {
            Kind::Action(id) => Ok(id),
            Kind::Query => Err("only an action may do this".into()),
        }
    }

    /// A document open in an editor at the resolved path `real`.
    fn open_at(&self, real: &Path) -> Option<&Document> {
        self.context
            .document
            .iter()
            .chain(&self.context.open)
            .find(|d| d.path == real || d.path.canonicalize().is_ok_and(|p| p == real))
    }
}

/// A store's data: one pack's instance.
pub struct Host {
    pub caps: Capabilities,
    pub roots: Vec<PathBuf>,
    pub data_dir: Option<PathBuf>,
    pub limits: StoreLimits,
    pub processes: Processes,
    pub call: Option<Call>,
    pub notices: Vec<String>,
    /// What an action said changed (`shown.changed`), until the app asks.
    pub changed: Vec<shown::Surface>,
}

impl Host {
    pub fn new(setup: &Setup) -> Host {
        Host {
            caps: setup.capabilities.clone(),
            roots: setup.roots.clone(),
            data_dir: setup.data_dir.clone(),
            limits: StoreLimitsBuilder::new()
                .memory_size(64 * 1024 * 1024)
                .table_elements(10_000)
                .instances(16)
                .tables(16)
                .memories(16)
                .build(),
            processes: Processes::new(
                setup.resolver.clone(),
                setup.wake.clone(),
                setup.process_timeout,
            ),
            call: None,
            notices: Vec::new(),
            changed: Vec::new(),
        }
    }

    fn call(&mut self) -> Result<&mut Call, String> {
        self.call
            .as_mut()
            .ok_or_else(|| "no call is running".into())
    }

    fn workspace_call(&mut self, write: bool) -> Result<&mut Call, String> {
        let granted = if write {
            self.caps.write_workspace
        } else {
            self.caps.read_workspace
        };
        if !granted {
            return Err(if write {
                "the pack did not ask for writeWorkspace".into()
            } else {
                "the pack did not ask for readWorkspace".into()
            });
        }
        self.call()
    }

    fn data_dir(&self) -> Result<&Path, String> {
        if !self.caps.data {
            return Err("the pack did not ask for data".into());
        }
        self.call.as_ref().ok_or("no call is running")?;
        self.data_dir
            .as_deref()
            .ok_or_else(|| "the pack has no data folder".into())
    }
}

/// A file's bytes as UTF-8 text within [`MAX_TEXT`]; it must be a regular
/// file.
pub fn read_text(path: &Path) -> Result<String, String> {
    let meta = std::fs::metadata(path).map_err(|e| e.to_string())?;
    if !meta.is_file() {
        return Err(format!("{} is not a file", path.display()));
    }
    if meta.len() > MAX_TEXT as u64 {
        return Err(format!("{} is larger than 8 MiB", path.display()));
    }
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .map_err(|e| e.to_string())?
        .take(MAX_TEXT as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    String::from_utf8(bytes).map_err(|_| format!("{} is not UTF-8 text", path.display()))
}

impl types::Host for Host {}

impl types2::Host for Host {}

impl settings::Host for Host {
    /// Only the pack's own keys are in the call's context: the app puts
    /// its page's keys there, by their name after `<pack-id>.`.
    fn get(&mut self, key: String) -> Option<String> {
        let call = self.call.as_ref()?;
        call.context
            .settings
            .iter()
            .find(|(k, _)| *k == key)
            .map(|(_, v)| v.to_string())
    }
}

impl shown::Host for Host {
    /// Heard from an action's `run` or `resume` alone: a call that answers
    /// what is shown cannot ask to be asked again.
    fn changed(&mut self, surface: shown::Surface) {
        let action = self
            .call
            .as_ref()
            .is_some_and(|c| matches!(c.kind, Kind::Action(_)));
        if action && !self.changed.contains(&surface) {
            self.changed.push(surface);
        }
    }

    fn chosen(&mut self) -> Option<String> {
        self.call.as_ref()?.context.chosen.clone()
    }
}

impl document::Host for Host {
    fn read(&mut self) -> Result<String, String> {
        if !self.caps.read_document {
            return Err("the pack did not ask for readDocument".into());
        }
        let call = self.call()?;
        call.context
            .document
            .as_ref()
            .map(|d| d.text.clone())
            .ok_or_else(|| "no document".into())
    }

    fn edit(&mut self, edits: Vec<types::Edit>) -> Result<(), String> {
        if !self.caps.edit_document {
            return Err("the pack did not ask for editDocument".into());
        }
        let call = self.call()?;
        call.action()?;
        let doc = call.context.document.as_ref().ok_or("no document")?;
        let chars = doc.text.chars().count();
        let mut all = call.edits.clone();
        for e in edits {
            let (start, end) = (e.range.start as usize, e.range.end as usize);
            if start > end || end > chars {
                return Err(format!("the edit {start}..{end} is outside the document"));
            }
            if e.text.len() > MAX_TEXT {
                return Err("an edit is larger than 8 MiB".into());
            }
            all.push(Edit {
                range: start..end,
                text: e.text,
            });
        }
        all.sort_by_key(|e| (e.range.start, e.range.end));
        if all.windows(2).any(|w| w[0].range.end > w[1].range.start) {
            return Err("the edits overlap".into());
        }
        call.edits = all;
        Ok(())
    }
}

impl workspace::Host for Host {
    fn roots(&mut self) -> Result<Vec<String>, String> {
        self.workspace_call(false)?;
        Ok(self
            .roots
            .iter()
            .map(|r| r.to_string_lossy().into_owned())
            .collect())
    }

    fn read(&mut self, path: String) -> Result<String, String> {
        let roots = self.roots.clone();
        let call = self.workspace_call(false)?;
        let real = confine(&path, &roots)?;
        if let Some((_, text)) = call.writes.iter().find(|(p, _)| *p == real) {
            return Ok(text.clone());
        }
        if let Some(doc) = call.open_at(&real) {
            return Ok(doc.text.clone());
        }
        let text = read_text(&real)?;
        call.seen.entry(real).or_insert_with(|| text.clone());
        Ok(text)
    }

    fn list(&mut self, path: String) -> Result<Vec<workspace::Entry>, String> {
        let roots = self.roots.clone();
        self.workspace_call(false)?;
        let real = confine(&path, &roots)?;
        let mut out = Vec::new();
        for entry in std::fs::read_dir(&real).map_err(|e| e.to_string())? {
            let entry = entry.map_err(|e| e.to_string())?;
            let is_dir = entry.file_type().is_ok_and(|t| t.is_dir());
            out.push(workspace::Entry {
                name: entry.file_name().to_string_lossy().into_owned(),
                is_dir,
            });
            if out.len() > MAX_ENTRIES {
                return Err(format!("{path} has more than {MAX_ENTRIES} entries"));
            }
        }
        out.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(out)
    }

    fn write(&mut self, path: String, text: String) -> Result<(), String> {
        let roots = self.roots.clone();
        let call = self.workspace_call(true)?;
        call.action()?;
        if text.len() > MAX_TEXT {
            return Err("the text is larger than 8 MiB".into());
        }
        let real = confine(&path, &roots)?;
        if call.open_at(&real).is_none() && !call.seen.contains_key(&real) {
            let now = read_text(&real)?;
            call.seen.insert(real.clone(), now);
        }
        match call.writes.iter_mut().find(|(p, _)| *p == real) {
            Some(w) => w.1 = text,
            None => call.writes.push((real, text)),
        }
        Ok(())
    }
}

impl data::Host for Host {
    fn read(&mut self, name: String) -> Result<Option<String>, String> {
        let dir = self.data_dir()?.to_path_buf();
        let path = inside(&name, &dir)?;
        let call = self.call()?;
        if let Some((_, text)) = call.data.iter().find(|(p, _)| *p == path) {
            return Ok(Some(text.clone()));
        }
        if !path.exists() {
            return Ok(None);
        }
        read_text(&path).map(Some)
    }

    fn write(&mut self, name: String, text: String) -> Result<(), String> {
        let dir = self.data_dir()?.to_path_buf();
        let path = inside(&name, &dir)?;
        if text.len() > MAX_TEXT {
            return Err("the text is larger than 8 MiB".into());
        }
        let call = self.call()?;
        call.action()?;
        match call.data.iter_mut().find(|(p, _)| *p == path) {
            Some(w) => w.1 = text,
            None => call.data.push((path, text)),
        }
        Ok(())
    }
}

impl notify::Host for Host {
    fn notify(&mut self, message: String) {
        if self.call.is_some() && self.notices.len() < MAX_NOTICES {
            let mut message = message;
            if message.len() > MAX_NOTICE {
                let mut cut = MAX_NOTICE;
                while !message.is_char_boundary(cut) {
                    cut -= 1;
                }
                message.truncate(cut);
            }
            self.notices.push(message);
        }
    }
}

impl processes::Host for Host {
    fn start(
        &mut self,
        program: String,
        args: Vec<String>,
        cwd: Option<String>,
    ) -> Result<u32, String> {
        if self.caps.processes.is_empty() {
            return Err("the pack did not ask for processes".into());
        }
        if !self.caps.allows_program(&program) {
            return Err(format!("{program} is not among the manifest's programs"));
        }
        if args.iter().any(|a| a.contains('\0')) {
            return Err("an argument cannot hold a NUL".into());
        }
        let roots = self.roots.clone();
        let action = self.call()?.action()?.to_string();
        let dir = match &cwd {
            Some(dir) => confine(dir, &roots)?,
            None => roots
                .first()
                .ok_or("the workspace has no roots")?
                .canonicalize()
                .map_err(|e| e.to_string())?,
        };
        if !dir.is_dir() {
            return Err(format!("{} is not a folder", dir.display()));
        }
        self.processes.start(&action, &program, &args, &dir)
    }

    fn poll(&mut self, id: u32) -> Result<processes::News, String> {
        if self.caps.processes.is_empty() {
            return Err("the pack did not ask for processes".into());
        }
        let news = self.processes.poll(id)?;
        Ok(processes::News {
            lines: news
                .lines
                .into_iter()
                .map(|(stream, text)| processes::Line {
                    stream: match stream {
                        process::Stream::Stdout => types::Stream::Stdout,
                        process::Stream::Stderr => types::Stream::Stderr,
                    },
                    text,
                })
                .collect(),
            exit: news.exit.map(|exit| match exit {
                process::Exit::Code(c) => processes::Exit::Code(c),
                process::Exit::Signal(s) => processes::Exit::Signal(s),
                process::Exit::TimedOut => processes::Exit::TimedOut,
                process::Exit::Stopped => processes::Exit::Stopped,
            }),
        })
    }

    fn stop(&mut self, id: u32) {
        self.processes.stop(id);
    }
}

/// Makes what an action that returned `ok` asked for: its document's edits
/// and an open file's new text handed to the app, files written over the
/// bytes they were changed from, the data folder's files.
pub fn commit(call: Call, outcome: &mut Outcome) {
    outcome.edits = call.edits.clone();
    for (path, text) in &call.writes {
        if let Some(doc) = call.open_at(path) {
            if doc.text != *text {
                outcome.open_writes.push((doc.path.clone(), text.clone()));
            }
            continue;
        }
        let Some(before) = call.seen.get(path) else {
            continue;
        };
        if before == text {
            continue;
        }
        let written = match std::fs::read(path) {
            Ok(now) if now == before.as_bytes() => {
                std::fs::write(path, text).map_err(|e| e.to_string())
            }
            Ok(_) => Err("it changed on disk while the action ran".to_string()),
            Err(e) => Err(e.to_string()),
        };
        match written {
            Ok(()) => outcome.written.push(path.clone()),
            Err(e) => outcome
                .errors
                .push(format!("{} not written: {e}", path.display())),
        }
    }
    for (path, text) in &call.data {
        let written = path
            .parent()
            .map_or(Ok(()), std::fs::create_dir_all)
            .and_then(|()| std::fs::write(path, text));
        match written {
            Ok(()) => outcome.written.push(path.clone()),
            Err(e) => outcome
                .errors
                .push(format!("{} not written: {e}", path.display())),
        }
    }
}
