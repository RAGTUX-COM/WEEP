//! The C# and F# pack's rung 6 (`docs/csharp.md`, "Rung 6: IL, traces,
//! JSON, the test jump"), WEEP's own ids (Fleet has none):
//!
//! - `weep/dotnet/show-il-code` and `weep/dotnet/show-decompiled-code`:
//!   the IL or the decompiled C# of the active C# or F# file's project's
//!   built assembly, through ILSpy's `ilspycmd` (`weep_run::dotnet::ilspy`):
//!   the project built first (`dotnet build --no-restore`, rung 4's line),
//!   then the type under the caret (else the whole assembly) printed into a
//!   file of WEEP's cache (`decompiled/`) opened read-only, at the type's
//!   line, the C# with C#'s colours. A missing `ilspycmd` is said with its
//!   install line and a link that installs it into WEEP's folder
//!   (`tools/ilspycmd`) through `dotnet tool install --tool-path`, on the
//!   click only (rule 4, decision 9).
//! - `weep/dotnet/paste-json-as-classes` and `...-as-records`: the
//!   clipboard's JSON as C# types at the caret
//!   (`weep_run::dotnet::json_classes`), the `using` they need put with the
//!   file's usings, one undo step. An action, not a paste handler: WEEP's
//!   paste has no seam that offers anything, and Rider's two are actions.
//!
//! Offered (Goto, the keymap) where a C# or F# file is in the workspace,
//! the paste where a C# file is (`pack::LANGUAGE_ACTIONS`). Nothing runs
//! before the user asks.

use super::*;
use crate::actions::{
    DotnetPasteJsonAsClasses, DotnetPasteJsonAsRecords, DotnetShowDecompiledCode, DotnetShowIlCode,
};
use weep_run::dotnet::ilspy::{self, View};
use weep_run::dotnet::json_classes::{self, Shape};

/// The actions on the workspace's root.
pub(in crate::workspace) fn actions(d: Div, cx: &Context<Workspace>) -> Div {
    d.on_action(cx.listener(|this, _: &DotnetShowIlCode, _, cx| this.dotnet_view(View::Il, cx)))
        .on_action(cx.listener(|this, _: &DotnetShowDecompiledCode, _, cx| {
            this.dotnet_view(View::CSharp, cx)
        }))
        .on_action(cx.listener(|this, _: &DotnetPasteJsonAsClasses, _, cx| {
            this.paste_json(Shape::Classes, cx)
        }))
        .on_action(cx.listener(|this, _: &DotnetPasteJsonAsRecords, _, cx| {
            this.paste_json(Shape::Records, cx)
        }))
}

/// The ids' starts, as `pack::LANGUAGE_ACTIONS` names them.
const SHOW: &str = "weep/dotnet/show-";
const PASTE: &str = "weep/dotnet/paste-json-as-";

/// WEEP's own words (estimates).
fn title(view: View) -> &'static str {
    match view {
        View::Il => "Show IL Code",
        View::CSharp => "Show Decompiled C#",
    }
}

/// The folder of WEEP's own `ilspycmd`.
fn own_folder() -> Option<PathBuf> {
    Some(weep_settings::weep_config_dir()?.join(ilspy::OWN_FOLDER))
}

/// The `dotnet` a workspace's .NET processes run: the chosen install's
/// (`DOTNET_ROOT` of WEEP's .NET environment there), else `PATH`'s.
fn dotnet_program(root: &Path) -> Option<PathBuf> {
    let env = weep_toolchain::environment_of_at("dotnet", root);
    let chosen = env
        .iter()
        .find(|(name, _)| name == "DOTNET_ROOT")
        .and_then(|(_, value)| value.as_deref())
        .and_then(|dir| weep_toolchain::find_on("dotnet", Some(std::ffi::OsStr::new(dir))));
    chosen.or_else(|| weep_toolchain::find_on("dotnet", std::env::var_os("PATH").as_deref()))
}

/// The cache file a build writes the assembly's path into, one a build.
fn result_file(cache: &Path) -> PathBuf {
    static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    cache
        .join("decompiled")
        .join(format!("build-{}-{n}.txt", std::process::id()))
}

/// Whether `path` is a document of WEEP's decompiled views (in the
/// cache's `decompiled/`): no server is told of it.
pub(super) fn is_generated(path: &Path) -> bool {
    super::tests::cache_dir().is_some_and(|cache| path.starts_with(cache.join("decompiled")))
}

/// The folder of an assembly's documents in the cache: its name and a hash
/// of its path, so two projects' `App.dll` do not meet.
fn documents_folder(cache: &Path, assembly: &Path) -> PathBuf {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    assembly.hash(&mut hasher);
    let stem = assembly
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("assembly");
    cache
        .join("decompiled")
        .join(format!("{stem}-{:016x}", hasher.finish()))
}

/// What a failed build says: rung 2's restore words, else its first error
/// line, else its exit.
fn build_failure(output: &std::process::Output, args: &[String]) -> String {
    let text = String::from_utf8_lossy(&output.stdout).into_owned()
        + &String::from_utf8_lossy(&output.stderr);
    if let Some(words) = text
        .lines()
        .find_map(|l| weep_run::dotnet::restore_words(l, args))
    {
        return words;
    }
    match text.lines().find(|l| l.contains(": error ")) {
        Some(line) => format!("dotnet build failed: {}", line.trim()),
        None => format!(
            "dotnet build failed (exit code {})",
            output.status.code().unwrap_or(-1)
        ),
    }
}

/// The build, then `ilspycmd` (off the main thread): the document written
/// and the 0-based line of the type in it.
struct Job {
    view: View,
    dotnet: PathBuf,
    program: PathBuf,
    project: PathBuf,
    root: PathBuf,
    cache: PathBuf,
    type_name: Option<String>,
}

impl Job {
    fn run(self) -> Result<(PathBuf, usize), String> {
        let text = std::fs::read_to_string(&self.project).unwrap_or_default();
        let result = result_file(&self.cache);
        if let Some(dir) = result.parent() {
            std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        }
        let args = ilspy::build_line(
            &self.project,
            ilspy::framework_of(&text).as_deref(),
            &result,
        );
        let folder = self.project.parent().unwrap_or(&self.root).to_path_buf();
        let output = std::process::Command::new(&self.dotnet)
            .args(&args)
            .current_dir(&folder)
            .envs(weep_run::dotnet::environment(&self.root))
            .stdin(std::process::Stdio::null())
            .output()
            .map_err(|e| format!("{}: {e}", self.dotnet.display()))?;
        if !output.status.success() {
            let _ = std::fs::remove_file(&result);
            return Err(build_failure(&output, &args));
        }
        let answer = std::fs::read_to_string(&result)
            .map_err(|e| format!("the build's answer {}: {e}", result.display()))?;
        let _ = std::fs::remove_file(&result);
        let assembly = weep_run::dotnet::debug::built_assembly(&answer)?;
        let decompile = |type_name: Option<&str>| -> Result<String, String> {
            let mut command = std::process::Command::new(&self.program);
            command
                .args(ilspy::args(self.view, &assembly, type_name))
                .current_dir(&folder)
                .stdin(std::process::Stdio::null());
            for (name, value) in ilspy::environment(&self.root) {
                match value {
                    Some(value) => command.env(name, value),
                    None => command.env_remove(name),
                };
            }
            let output = command
                .output()
                .map_err(|e| format!("{}: {e}", self.program.display()))?;
            if output.status.success() {
                Ok(String::from_utf8_lossy(&output.stdout).into_owned())
            } else {
                Err(ilspy::failure_words(
                    output.status.code(),
                    &String::from_utf8_lossy(&output.stderr),
                    &String::from_utf8_lossy(&output.stdout),
                ))
            }
        };
        // A type the assembly does not name as the tree does (an F# module
        // the compiler renamed): the whole assembly instead.
        let mut type_name = self.type_name.clone();
        let text = match decompile(type_name.as_deref()) {
            Ok(text) => text,
            Err(_) if type_name.is_some() => {
                type_name = None;
                decompile(None)?
            }
            Err(e) => return Err(e),
        };
        let line = self.type_name.as_deref().and_then(|name| match self.view {
            View::Il => ilspy::il_type_line(&text, name),
            View::CSharp => ilspy::cs_type_line(&text, name),
        });
        let folder = documents_folder(&self.cache, &assembly);
        std::fs::create_dir_all(&folder).map_err(|e| format!("{}: {e}", folder.display()))?;
        let path = folder.join(ilspy::document_name(
            self.view,
            &assembly,
            type_name.as_deref(),
        ));
        // A document kept read-only before is made writable to be replaced.
        if let Ok(meta) = std::fs::metadata(&path) {
            let mut perms = meta.permissions();
            #[allow(clippy::permissions_set_readonly_false)]
            perms.set_readonly(false);
            let _ = std::fs::set_permissions(&path, perms);
        }
        std::fs::write(&path, text).map_err(|e| format!("{}: {e}", path.display()))?;
        Ok((path, line.unwrap_or(0)))
    }
}

impl Workspace {
    /// IL or decompiled C# of the active file's project's assembly.
    fn dotnet_view(&mut self, view: View, cx: &mut Context<Self>) {
        if self.present.hidden_language_actions().contains(&SHOW) {
            cx.propagate();
            return;
        }
        let title = title(view);
        let Some((path, types)) = self.types_at_caret(cx) else {
            let message = Some("Open a C# or F# file of a project first".to_string());
            self.notify(Level::Info, title, message, cx);
            return;
        };
        let dotnet_file =
            weep_lang::of_path(&path).is_some_and(|row| matches!(row.id, "csharp" | "fsharp"));
        let name = path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .to_string();
        if !dotnet_file {
            let message = Some(format!("{name} is no C# or F# file"));
            self.notify(Level::Info, title, message, cx);
            return;
        }
        let Some(project) = weep_run::dotnet::project_of(&path, &self.root) else {
            let message = Some(format!("{name} is in no project (.csproj or .fsproj)"));
            self.notify(Level::Info, title, message, cx);
            return;
        };
        let own = own_folder();
        let Some(program) = ilspy::find(own.as_deref(), std::env::var_os("PATH").as_deref()) else {
            self.ilspycmd_missing(cx);
            return;
        };
        let Some(dotnet) = dotnet_program(&self.root) else {
            let message = Some("No dotnet was found to build the project with".to_string());
            self.notify(Level::Error, title, message, cx);
            return;
        };
        let Some(cache) = super::tests::cache_dir() else {
            return;
        };
        if !self.dotnet_views.insert(view_key(view)) {
            return;
        }
        let project_name = project
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or_default()
            .to_string();
        self.notify(
            Level::Info,
            format!("Building {project_name}..."),
            Some(format!("{title}: the project is built first")),
            cx,
        );
        let job = Job {
            view,
            dotnet,
            program,
            project,
            root: self.root.clone(),
            cache,
            type_name: types.first().map(|t| t.full_name.clone()),
        };
        cx.spawn(async move |this, cx| {
            let done = cx.background_spawn(async move { job.run() }).await;
            let _ = this.update(cx, |this, cx| {
                this.dotnet_views.remove(view_key(view));
                match done {
                    Ok((path, line)) => this.open_generated(path, line, cx),
                    Err(message) => this.notify(Level::Error, title, Some(message), cx),
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// A document WEEP wrote for the user to read: opened read-only at
    /// `line` (0-based).
    fn open_generated(&mut self, path: PathBuf, line: usize, cx: &mut Context<Self>) {
        self.record_history(cx);
        self.open_path(path.clone(), false, cx);
        if let Some(doc) = self
            .documents
            .iter()
            .find(|d| d.read(cx).path.as_deref() == Some(path.as_path()))
            .cloned()
        {
            doc.update(cx, |d, cx| d.hold_read_only(cx));
        }
        let editor = self
            .active_editor()
            .filter(|e| e.read(cx).path(cx).as_deref() == Some(path.as_path()))
            .cloned();
        if let Some(editor) = editor {
            editor.update(cx, |e, cx| e.goto(line, 0, cx));
        }
        self.focus_active_editor(cx);
    }

    /// No `ilspycmd`: said with its install line, and, where `dotnet` is
    /// on `PATH`, a link that installs it into WEEP's folder.
    fn ilspycmd_missing(&mut self, cx: &mut Context<Self>) {
        let text = format!(
            "ilspycmd (ILSpy's command line, MIT) was not found in WEEP's folder or on PATH.\nInstall it with: {}",
            ilspy::INSTALL_LINE
        );
        let can = own_folder().is_some()
            && weep_toolchain::find_on("dotnet", std::env::var_os("PATH").as_deref()).is_some();
        if !can {
            self.notify(Level::Error, "ilspycmd is missing", Some(text), cx);
            return;
        }
        let weak = cx.weak_entity();
        let install: crate::notifications::LinkFn = Rc::new(move |_, cx| {
            let _ = weak.update(cx, |this, cx| this.install_ilspycmd(cx));
        });
        self.notifications.update(cx, |n, cx| {
            let link = (super::smart::install::INSTALL_LINK.into(), install);
            n.push_linked(Level::Error, "ilspycmd is missing", Some(text), link, cx)
        });
    }

    /// The link's click: `dotnet tool install --tool-path <WEEP's folder>
    /// ilspycmd`, off the main thread, in that folder, under WEEP's .NET
    /// environment.
    fn install_ilspycmd(&mut self, cx: &mut Context<Self>) {
        let Some(folder) = own_folder() else { return };
        let Some(dotnet) = weep_toolchain::find_on("dotnet", std::env::var_os("PATH").as_deref())
        else {
            return;
        };
        let package = weep_lang::Package {
            manager: "dotnet",
            packages: &[ilspy::PROGRAM],
        };
        let Some(args) = weep_lsp::servers::install_args(&package, &folder) else {
            return;
        };
        if !self.dotnet_views.insert("install") {
            return;
        }
        self.notify(Level::Info, "Installing ilspycmd...", None, cx);
        let env = weep_toolchain::environment_of("dotnet");
        cx.spawn(async move |this, cx| {
            let shown = dotnet.display().to_string();
            let done = cx
                .background_spawn(async move {
                    std::fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
                    let mut command = std::process::Command::new(&dotnet);
                    command
                        .args(&args)
                        .current_dir(&folder)
                        .stdin(std::process::Stdio::null());
                    for (name, value) in &env {
                        match value {
                            Some(value) => command.env(name, value),
                            None => command.env_remove(name),
                        };
                    }
                    #[cfg(windows)]
                    {
                        use std::os::windows::process::CommandExt;
                        command.creation_flags(0x0800_0000);
                    }
                    command.output().map_err(|e| e.to_string())
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.dotnet_views.remove("install");
                match done {
                    Ok(output) if output.status.success() => {
                        this.notify(Level::Success, "Installed ilspycmd", None, cx)
                    }
                    Ok(output) => {
                        let mut text = String::from_utf8_lossy(&output.stderr).into_owned();
                        text.push_str(&String::from_utf8_lossy(&output.stdout));
                        let text = super::smart::install::failure_text(
                            &shown,
                            output.status.code(),
                            &text,
                        );
                        this.notify_error("ilspycmd was not installed", text, cx);
                    }
                    Err(e) => {
                        let text = format!("{shown}: {e}");
                        this.notify_error("ilspycmd was not installed", text, cx);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// The clipboard's JSON as C# types at the caret of a C# file.
    fn paste_json(&mut self, shape: Shape, cx: &mut Context<Self>) {
        if self.present.hidden_language_actions().contains(&PASTE) {
            cx.propagate();
            return;
        }
        let title = match shape {
            Shape::Classes => "Paste JSON as Classes",
            Shape::Records => "Paste JSON as Records",
        };
        let Some(editor) = self.active_editor().cloned() else {
            return;
        };
        let path = editor.read(cx).path(cx);
        let csharp = path
            .as_deref()
            .and_then(weep_lang::of_path)
            .is_some_and(|row| row.id == "csharp");
        if !csharp {
            let message = Some("It pastes into a C# file".to_string());
            self.notify(Level::Info, title, message, cx);
            return;
        }
        let Some(json) = cx.read_from_clipboard().and_then(|item| item.text()) else {
            let message = Some("The clipboard holds no text".to_string());
            self.notify(Level::Info, title, message, cx);
            return;
        };
        let document = editor.read(cx).document.clone();
        let (unit, text, line_indent) = {
            let range = editor.update(cx, |e, cx| e.selection_range(cx));
            let d = document.read(cx);
            let text = d.buffer.text();
            let start = d.buffer.char_to_byte(range.start);
            let line_start = text[..start].rfind('\n').map_or(0, |i| i + 1);
            let before = &text[line_start..start];
            // The caret's line's indent, where only white space is before it.
            let indent = if before.trim().is_empty() {
                before.to_string()
            } else {
                String::new()
            };
            (d.buffer.indent.unit(), text, indent)
        };
        let made = match json_classes::to_csharp(&json, shape, &unit) {
            Ok(made) => made,
            Err(message) => {
                self.notify(Level::Info, title, Some(message), cx);
                return;
            }
        };
        let code = json_classes::indented(&made.code, &line_indent);
        let range = editor.update(cx, |e, cx| e.selection_range(cx));
        let mut edits = vec![(range.clone(), code.clone())];
        let mut shift = 0;
        for namespace in &made.usings {
            if let Some((at, put)) = json_classes::using_place(&text, namespace) {
                if at <= range.start {
                    shift += put.chars().count();
                }
                edits.push((at..at, put));
            }
        }
        let caret = range.start + shift + code.chars().count();
        editor.update(cx, |e, cx| {
            e.replace_and_select(edits, std::iter::once(caret..caret).collect(), cx)
        });
    }
}

/// The key of a job running, one of each at a time.
fn view_key(view: View) -> &'static str {
    match view {
        View::Il => "il",
        View::CSharp => "cs",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_assemblys_documents_are_its_own() {
        let cache = Path::new("/c");
        let a = documents_folder(cache, Path::new("/w/A/bin/App.dll"));
        let b = documents_folder(cache, Path::new("/w/B/bin/App.dll"));
        assert_ne!(a, b);
        assert!(
            a.starts_with("/c/decompiled")
                && a.file_name().unwrap().to_str().unwrap().starts_with("App-")
        );
        assert_eq!(a, documents_folder(cache, Path::new("/w/A/bin/App.dll")));
        assert!(result_file(cache).starts_with("/c/decompiled"));
    }

    #[cfg(unix)]
    #[test]
    fn a_failed_build_says_why() {
        use std::os::unix::process::ExitStatusExt;
        let output = |text: &str| std::process::Output {
            status: std::process::ExitStatus::from_raw(1 << 8),
            stdout: text.as_bytes().to_vec(),
            stderr: Vec::new(),
        };
        let args = vec!["build".to_string(), "/w/App/App.csproj".to_string()];
        let error = "/w/App/Program.cs(3,1): error CS1002: ; expected [/w/App/App.csproj]\n";
        assert_eq!(
            build_failure(&output(error), &args),
            "dotnet build failed: /w/App/Program.cs(3,1): error CS1002: ; expected [/w/App/App.csproj]"
        );
        assert_eq!(
            build_failure(&output(""), &args),
            "dotnet build failed (exit code 1)"
        );
        let restore = "/usr/share/dotnet/sdk/10.0.404/Sdks/Microsoft.NET.Sdk/targets/Microsoft.PackageDependencyResolution.targets(266,5): error NETSDK1004: Assets file '/w/App/obj/project.assets.json' not found. Run a NuGet package restore to generate this file. [/w/App/App.csproj]\n";
        assert!(build_failure(&output(restore), &args).contains("dotnet restore"));
    }
}
