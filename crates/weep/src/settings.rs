//! The settings in the app: the merged [`weep_settings::Settings`] as a global,
//! the [`Metrics`] and [`Theme`] globals derived from it, a once-a-second
//! poll of both files for live reload, and the `zoom-*` actions, which Fleet
//! persists as `zoomLevel` in the settings file. The [`Skin`] global follows
//! `weep.skin`, WEEP's own key. Fleet's theme "Sync with OS" is Fleet Dark
//! or Fleet Light by the system's appearance, looked at with the files.

use crate::skin::Skin;
use crate::theme::{Metrics, Theme, ThemeSource};
use gpui::{App, Global};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::Duration;
use weep_settings::{Paths, Settings, Watcher, ZOOM_MAX, ZOOM_MIN};

/// What the command line fixed for this run, overriding the files.
#[derive(Clone, Debug, Default)]
pub struct Overrides {
    pub theme: Option<ThemeSource>,
    pub zoom: Option<f32>,
    pub skin: Option<Skin>,
}

pub struct AppSettings {
    pub settings: Settings,
    pub paths: Option<Paths>,
    pub overrides: Overrides,
    watcher: Option<Watcher>,
    theme_name: String,
    /// The system's appearance is dark, for "Sync with OS".
    dark: bool,
    /// The last save's error, until a save works: the same one is shown once.
    save_error: Option<String>,
    /// M10: each open workspace's own settings file (`.weep/settings.json`,
    /// else Fleet's `.fleet/settings.json`) over the user's settings (the
    /// Settings tool's workspace scope).
    workspaces: HashMap<PathBuf, WorkspaceLayer>,
}

/// A workspace's own keys and the settings they make with the user's.
pub struct WorkspaceLayer {
    pub keys: serde_json::Map<String, serde_json::Value>,
    /// Both places of the file: a write to either, or `.weep`'s appearing
    /// over Fleet's, reads it again.
    stamp: weep_folder::Stamp,
    pub effective: Settings,
}

impl WorkspaceLayer {
    fn read(root: &Path, user: &Settings) -> WorkspaceLayer {
        let keys = weep_settings::workspace::read(root).unwrap_or_else(|e| {
            eprintln!("weep: {e:#}; ignored");
            Default::default()
        });
        WorkspaceLayer {
            effective: user.with_workspace(&keys),
            stamp: weep_settings::workspace::stamp(root),
            keys,
        }
    }
}

impl Global for AppSettings {}

impl AppSettings {
    pub fn zoom(&self) -> f32 {
        self.overrides
            .zoom
            .unwrap_or_else(|| self.settings.zoom_level())
    }

    pub fn skin(&self) -> Skin {
        self.overrides
            .skin
            .unwrap_or_else(|| Skin::parse(self.settings.weep_skin()).unwrap_or_default())
    }

    fn theme_source(&self) -> ThemeSource {
        match &self.overrides.theme {
            Some(ThemeSource::Bundled(name)) if name == SYNC_WITH_OS => {
                ThemeSource::parse(synced(name, self.dark))
            }
            Some(source) => source.clone(),
            None => ThemeSource::parse(synced(self.settings.theme(), self.dark)),
        }
    }

    /// A key set from the Settings tool wins over its command-line override.
    fn drop_override(&mut self, key: &str) {
        match key {
            "zoomLevel" => self.overrides.zoom = None,
            "theme" => self.overrides.theme = None,
            "weep.skin" => self.overrides.skin = None,
            _ => {}
        }
    }
}

/// Fleet's `theme` value that follows the system's light or dark appearance.
pub const SYNC_WITH_OS: &str = "sync-with-os";

/// The theme `name` stands for: "Sync with OS" is Fleet Dark while the
/// system is `dark`, else Fleet Light; any other name itself.
fn synced(name: &str, dark: bool) -> &str {
    match name {
        SYNC_WITH_OS if dark => "dark",
        SYNC_WITH_OS => "light",
        name => name,
    }
}

/// Whether the system's appearance is dark.
fn system_dark(cx: &App) -> bool {
    matches!(
        cx.window_appearance(),
        gpui::WindowAppearance::Dark | gpui::WindowAppearance::VibrantDark
    )
}

/// Loads the files, sets the `AppSettings`, `Metrics` and `Theme` globals.
pub fn init(overrides: Overrides, cx: &mut App) {
    let paths = Paths::for_machine();
    let settings = paths.as_ref().map(Settings::load).unwrap_or_default();
    let watcher = paths.clone().map(Watcher::new);
    let app = AppSettings {
        settings,
        paths,
        overrides,
        watcher,
        theme_name: String::new(),
        dark: system_dark(cx),
        save_error: None,
        workspaces: HashMap::new(),
    };
    let theme = load_theme(&app.theme_source(), &app.settings);
    let theme_name = app.theme_source_name();
    cx.set_global(Metrics::for_settings(app.zoom(), &app.settings));
    cx.set_global(app.skin());
    cx.set_global(theme);
    let mut app = app;
    app.theme_name = theme_name;
    cx.set_global(app);
}

impl AppSettings {
    fn theme_source_name(&self) -> String {
        format!("{:?}", self.theme_source())
    }
}

fn editor_family(settings: &Settings) -> gpui::SharedString {
    settings
        .editor_font_family()
        .map(|name| name.to_owned().into())
        .unwrap_or_else(|| crate::assets::MONO_FONT.into())
}

fn load_theme(source: &ThemeSource, settings: &Settings) -> Theme {
    let mut theme = match Theme::load(source) {
        Ok(t) => t,
        Err(e) => {
            eprintln!("weep: {e:#}; using the bundled dark theme");
            Theme::load(&ThemeSource::Bundled("dark".into())).expect("bundled dark theme")
        }
    };
    theme.mono_font = editor_family(settings);
    theme
}

/// Re-reads the files and applies what changed: the theme, the zoom, the
/// editor font. Every window is redrawn.
pub fn reload(cx: &mut App) {
    let paths = cx.global::<AppSettings>().paths.clone();
    if let Some(paths) = paths {
        cx.global_mut::<AppSettings>().settings.reload(&paths);
    }
    apply(cx);
}

/// Each workspace's settings again over the user's; `reread` reads the
/// workspace files that changed on disk too. True when a workspace file had.
fn relayer(app: &mut AppSettings, reread: bool) -> bool {
    let mut changed = false;
    let user = app.settings.clone();
    for (root, layer) in app.workspaces.iter_mut() {
        if reread && weep_settings::workspace::stamp(root) != layer.stamp {
            *layer = WorkspaceLayer::read(root, &user);
            changed = true;
        } else {
            layer.effective = user.with_workspace(&layer.keys);
        }
    }
    changed
}

/// M10: a workspace window opened on `root`: its own settings file
/// (`.weep/settings.json` over `.fleet/settings.json`) is read, and both
/// places followed while the app runs.
pub fn register_workspace(root: &Path, cx: &mut App) {
    let app = cx.global_mut::<AppSettings>();
    if !app.workspaces.contains_key(root) {
        let layer = WorkspaceLayer::read(root, &app.settings);
        app.workspaces.insert(root.to_path_buf(), layer);
    }
}

/// The settings that apply in the workspace on `root`: its own file's keys
/// over the user's (the user's alone for a workspace not registered).
pub fn for_root<'a>(cx: &'a App, root: &Path) -> &'a Settings {
    let app = cx.global::<AppSettings>();
    app.workspaces
        .get(root)
        .map(|l| &l.effective)
        .unwrap_or(&app.settings)
}

/// The settings for a file: those of the workspace that holds it (the
/// deepest root), else the user's.
pub fn for_path<'a>(cx: &'a App, path: &Path) -> &'a Settings {
    let app = cx.global::<AppSettings>();
    app.workspaces
        .iter()
        .filter(|(root, _)| path.starts_with(root))
        .max_by_key(|(root, _)| root.components().count())
        .map(|(_, l)| &l.effective)
        .unwrap_or(&app.settings)
}

/// The root of the workspace that holds `path` (the deepest), if any.
pub fn root_of(cx: &App, path: &Path) -> Option<PathBuf> {
    cx.global::<AppSettings>()
        .workspaces
        .keys()
        .filter(|root| path.starts_with(root))
        .max_by_key(|root| root.components().count())
        .cloned()
}

/// The workspace file's own value of `key`, if it sets one.
pub fn workspace_value<'a>(cx: &'a App, root: &Path, key: &str) -> Option<&'a serde_json::Value> {
    cx.global::<AppSettings>()
        .workspaces
        .get(root)
        .and_then(|l| l.keys.get(key))
}

/// The Settings tool's workspace scope wrote a value (`None` takes the key
/// out): into the workspace's `.weep/settings.json`, then applied.
pub fn set_workspace_value(root: &Path, key: &str, value: Option<serde_json::Value>, cx: &mut App) {
    if let Err(e) = weep_settings::workspace::set_key(root, key, value) {
        let error = format!("{e:#}");
        eprintln!("weep: cannot save settings: {error}");
        crate::workspace::notify_settings_error(error, cx);
    }
    let app = cx.global_mut::<AppSettings>();
    let layer = WorkspaceLayer::read(root, &app.settings);
    app.workspaces.insert(root.to_path_buf(), layer);
    apply(cx);
}

/// Derives the globals from the current settings and redraws.
pub fn apply(cx: &mut App) {
    // M10: the workspaces' settings follow the user's.
    relayer(cx.global_mut::<AppSettings>(), false);
    let dark = system_dark(cx);
    cx.global_mut::<AppSettings>().dark = dark;
    let app = cx.global::<AppSettings>();
    let name = app.theme_source_name();
    let zoom = app.zoom();
    if app.theme_name != name {
        let theme = load_theme(&app.theme_source(), &app.settings);
        cx.set_global(theme);
        cx.global_mut::<AppSettings>().theme_name = name;
    } else {
        let mono = editor_family(&app.settings);
        if cx.global::<Theme>().mono_font != mono {
            cx.global_mut::<Theme>().mono_font = mono;
        }
    }
    let metrics = Metrics::for_settings(zoom, &cx.global::<AppSettings>().settings);
    if *cx.global::<Metrics>() != metrics {
        cx.set_global(metrics);
    }
    let skin = cx.global::<AppSettings>().skin();
    if Skin::current(cx) != skin {
        cx.set_global(skin);
    }
    // The packs follow the user's selection and their folders, at once
    // (`pack_live.rs`).
    crate::pack_live::follow(cx);
    // The `keymap` preset bound again when it changed.
    crate::keymap::refresh(cx);
    cx.refresh_windows();
}

/// Polls both settings files once a second; a change reloads them (and
/// the user's `keymap.json`: a change binds the keymap again). The
/// look itself only reads the global: taking it mutably tells every
/// observer of the settings, and some repaint, so an idle window drew a
/// frame a second.
pub fn watch(cx: &mut App) {
    cx.spawn(async move |cx| loop {
        cx.background_executor().timer(Duration::from_secs(1)).await;
        let changed = cx.update(|cx| {
            let app = cx.global::<AppSettings>();
            app.watcher.as_ref().is_some_and(Watcher::has_changed)
        }) && cx.update(|cx| {
            cx.global_mut::<AppSettings>()
                .watcher
                .as_mut()
                .is_some_and(Watcher::changed)
        });
        if changed {
            cx.update(reload);
        } else if cx.update(|cx| workspace_files_changed(cx.global::<AppSettings>()))
            && cx.update(|cx| relayer(cx.global_mut::<AppSettings>(), true))
        {
            // M10: a workspace's own file changed.
            cx.update(apply);
        } else {
            // The user's `keymap.json` written outside the Keymap tab.
            cx.update(crate::keymap::refresh);
        }
        // Vim mode's vimrc and state (`vim_rc.rs`): the mode turned on, the
        // file changed, the minute's write.
        cx.update(crate::vim_rc::tick);
        // Helix mode's config (`helix.rs`): the mode turned on, the file changed.
        cx.update(crate::helix::tick);
        // "Sync with OS": the system's appearance changed.
        cx.update(|cx| {
            let app = cx.global::<AppSettings>();
            if app_syncs(app) && app.dark != system_dark(cx) {
                apply(cx);
            }
        });
    })
    .detach();
}

/// Whether the theme follows the system's appearance.
fn app_syncs(app: &AppSettings) -> bool {
    match &app.overrides.theme {
        Some(ThemeSource::Bundled(name)) => name == SYNC_WITH_OS,
        Some(_) => false,
        None => app.settings.theme() == SYNC_WITH_OS,
    }
}

/// Whether a workspace's own settings file was written since it was read.
fn workspace_files_changed(app: &AppSettings) -> bool {
    app.workspaces
        .iter()
        .any(|(root, layer)| weep_settings::workspace::stamp(root) != layer.stamp)
}

/// Writes the changed keys to WEEP's file. A failure (the file there cannot
/// be read, so it is not overwritten) leaves the change for this session and
/// is told on stderr, and in a window unless it is the one told last.
fn save(cx: &mut App) {
    let app = cx.global_mut::<AppSettings>();
    let Some(paths) = app.paths.clone() else {
        return;
    };
    match app.settings.save(&paths.weep) {
        Ok(()) => {
            app.save_error = None;
            // What else the files hold now counts too, so settling the
            // watcher hides no change made outside. It settles first: one
            // made while the files are read is then still reported.
            if let Some(w) = app.watcher.as_mut() {
                w.settle();
            }
            app.settings.reload(&paths);
        }
        Err(e) => {
            let error = format!("{e:#}");
            eprintln!("weep: cannot save settings: {error}");
            if app.save_error.as_ref() != Some(&error) {
                app.save_error = Some(error.clone());
                crate::workspace::notify_settings_error(error, cx);
            }
        }
    }
}

/// The Settings tool wrote a value: into WEEP's file, then applied.
pub fn set_value(key: &str, value: serde_json::Value, cx: &mut App) {
    {
        let app = cx.global_mut::<AppSettings>();
        app.drop_override(key);
        app.settings.set(key, value);
    }
    save(cx);
    apply(cx);
}

/// The Settings tool's "Reset to default" in the global scope
/// (`weep_settings::reset::apply_global`): the default written into WEEP's
/// file, or the key taken out of it where WEEP has none to write.
pub fn reset_value(key: &str, default: &serde_json::Value, cx: &mut App) {
    {
        let app = cx.global_mut::<AppSettings>();
        app.drop_override(key);
        weep_settings::reset::apply_global(&mut app.settings, key, default);
    }
    save(cx);
    apply(cx);
}

/// The same in a workspace's scope (`weep_settings::reset::apply_workspace`).
pub fn reset_workspace_value(root: &Path, key: &str, default: &serde_json::Value, cx: &mut App) {
    if let Err(e) = weep_settings::reset::apply_workspace(root, key, default) {
        let error = format!("{e:#}");
        eprintln!("weep: cannot save settings: {error}");
        crate::workspace::notify_settings_error(error, cx);
    }
    let app = cx.global_mut::<AppSettings>();
    let layer = WorkspaceLayer::read(root, &app.settings);
    app.workspaces.insert(root.to_path_buf(), layer);
    apply(cx);
}

/// A workspace's own settings file's keys, as last read.
pub fn workspace_keys<'a>(
    cx: &'a App,
    root: &Path,
) -> Option<&'a serde_json::Map<String, serde_json::Value>> {
    cx.global::<AppSettings>()
        .workspaces
        .get(root)
        .map(|l| &l.keys)
}

/// `zoom-in`, `zoom-out`, `reset-zoom`: one step of `zoomLevel`, written to
/// WEEP's settings file as Fleet writes it to its own.
pub fn set_zoom(zoom: f32, cx: &mut App) {
    // Whole percents divided as f64: an f32's 1.1 widened is 1.100000023841858
    // in the file and on the Settings page.
    let zoom = f64::from((zoom.clamp(ZOOM_MIN, ZOOM_MAX) * 100.).round()) / 100.;
    {
        let app = cx.global_mut::<AppSettings>();
        app.overrides.zoom = None;
        app.settings.set("zoomLevel", serde_json::json!(zoom));
    }
    save(cx);
    apply(cx);
}

pub fn step_zoom(up: bool, cx: &mut App) {
    if let Some(level) = next_zoom(cx.global::<AppSettings>().zoom(), up) {
        set_zoom(level, cx);
    }
}

fn next_zoom(current: f32, up: bool) -> Option<f32> {
    let mut levels = crate::settings_schema::ZOOMS
        .iter()
        .filter_map(|(value, _)| value.parse::<f32>().ok());
    if up {
        levels.find(|&z| z > current)
    } else {
        levels.rfind(|&z| z < current)
    }
}

pub fn reset_zoom(cx: &mut App) {
    set_zoom(1.0, cx);
}

/// The path of WEEP's own settings file, for `edit-settings-file`.
pub fn settings_file(cx: &App) -> Option<std::path::PathBuf> {
    cx.global::<AppSettings>()
        .paths
        .as_ref()
        .map(|p| p.weep.clone())
}

/// The path of WEEP's own keymap file, for `edit-keymap-file`.
pub fn keymap_file() -> Option<std::path::PathBuf> {
    weep_settings::weep_config_dir().map(|d| d.join("keymap.json"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_fresh_theme_starts_with_the_configured_editor_font() {
        let source = ThemeSource::Bundled("dark".into());
        let mut settings = Settings::default();
        let family = |s: &Settings| load_theme(&source, s).mono_font;
        assert_eq!(family(&settings).as_ref(), crate::assets::MONO_FONT);
        settings.set("editor.fontFamily", "Fira Code".into());
        assert_eq!(family(&settings).as_ref(), "Fira Code");
        settings.set("editor.fontFamily", "".into());
        assert_eq!(family(&settings).as_ref(), crate::assets::MONO_FONT);
    }

    #[test]
    fn window_shortcuts_follow_zoom_presets_in_both_directions() {
        let levels = [0.7, 0.8, 0.9, 1., 1.1, 1.2, 1.3, 1.5, 1.7, 2., 2.5, 3.];
        for pair in levels.windows(2) {
            assert_eq!(next_zoom(pair[0], true), Some(pair[1]));
            assert_eq!(next_zoom(pair[1], false), Some(pair[0]));
        }
        assert_eq!(next_zoom(1.25, true), Some(1.3));
        assert_eq!(next_zoom(1.25, false), Some(1.2));
        assert_eq!(next_zoom(ZOOM_MIN, false), None);
        assert_eq!(next_zoom(ZOOM_MAX, true), None);
    }

    #[test]
    fn sync_with_os_follows_the_appearance() {
        assert_eq!(synced(SYNC_WITH_OS, true), "dark");
        assert_eq!(synced(SYNC_WITH_OS, false), "light");
        assert_eq!(synced("dark_purple", false), "dark_purple");
        assert_eq!(synced("light", true), "light");
    }
}
