//! The state a worksace was left with: which panels are open and how wide,
//! the recent files (what Fleet keeps as `RecentNavigationEntity` rows) and
//! whether the Goto preview is hidden (`GotoPanelViewState.isPreviewHidden`),
//! kept per workspace root in `~/.config/weep/layout.json` (Fleet keeps the
//! same in its local storage). The roots in the file, by when they were last
//! opened, are the recent workspaces.
//!
//! The workspace's breakpoints (M8) live in the same entry under
//! `breakpoints`, written on their own ([`Layout::save_breakpoints`]) and
//! kept when the rest of the entry is saved; so do its exception
//! breakpoints under `exceptionBreakpoints` ([`Layout::save_exceptions`]).

use crate::breakpoints::ExceptionBreakpoint;
use serde_json::{json, Map, Value};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PanelLayout {
    pub open: bool,
    pub size: f32,
}

/// The tools of one of a panel's halves, by their saved names
/// (`Tool::saved_name`), in the tab row's order, and the one shown.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct HalfTools {
    pub tools: Vec<String>,
    pub active: usize,
}

/// What a panel held: one half, or two with the first one's share.
#[derive(Clone, Debug, PartialEq)]
pub struct PanelTools {
    pub halves: Vec<HalfTools>,
    pub ratio: f32,
}

/// A panel as it was left, less the tabs a restart cannot bring back: each
/// half's tabs by saved name (`None`: such a tab) and the active one. The
/// tab shown is then the one that takes its place in the row, as after a
/// close; a half left with none goes, so the panel is whole again. The
/// second value is false when the panel had tabs and has none now: it
/// opens shut then, not empty.
pub fn kept_tools(halves: &[(Vec<Option<&str>>, usize)], ratio: f32) -> (PanelTools, bool) {
    let had = halves.iter().any(|(tabs, _)| !tabs.is_empty());
    let mut kept: Vec<HalfTools> = halves
        .iter()
        .map(|(tabs, active)| {
            let tools: Vec<String> = tabs.iter().flatten().map(|t| t.to_string()).collect();
            let before = tabs.iter().take(*active).flatten().count();
            HalfTools {
                active: before.min(tools.len().saturating_sub(1)),
                tools,
            }
        })
        .collect();
    let any = kept.iter().any(|h| !h.tools.is_empty());
    if any {
        // An empty half the user split off stays; one emptied here goes.
        let mut was = halves.iter();
        kept.retain(|h| {
            let emptied = was.next().is_some_and(|(tabs, _)| !tabs.is_empty());
            !h.tools.is_empty() || !emptied
        });
    } else {
        kept.truncate(1);
    }
    (
        PanelTools {
            halves: kept,
            ratio,
        },
        any || !had,
    )
}

fn panel_tools_json(tools: &PanelTools) -> Value {
    Value::Array(
        tools
            .halves
            .iter()
            .map(|h| json!({"tools": h.tools, "active": h.active}))
            .collect(),
    )
}

/// The `halves` and `ratio` of a panel's entry; `None` where an older WEEP
/// wrote it or it cannot be read, and the panel opens with its own tools.
fn panel_tools_from_json(panel: &Value) -> Option<PanelTools> {
    let halves: Vec<HalfTools> = panel
        .get("halves")?
        .as_array()?
        .iter()
        .take(2)
        .map(|h| {
            let tools: Vec<String> = h
                .get("tools")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(|t| t.as_str().map(str::to_string))
                .collect();
            let active = h.get("active").and_then(Value::as_u64).unwrap_or(0) as usize;
            HalfTools {
                active: active.min(tools.len().saturating_sub(1)),
                tools,
            }
        })
        .collect();
    let ratio = panel.get("ratio").and_then(Value::as_f64).unwrap_or(0.5) as f32;
    (!halves.is_empty()).then_some(PanelTools {
        halves,
        ratio: ratio.clamp(0.1, 0.9),
    })
}

#[derive(Clone, Debug, PartialEq)]
pub struct Layout {
    pub left: PanelLayout,
    pub bottom: PanelLayout,
    pub right: PanelLayout,
    /// The tools the three held, in their order (Fleet keeps an anchor a
    /// tool: its panel's half and its kind). `None`: not known, the tools
    /// a new workspace has.
    pub tools: [Option<PanelTools>; 3],
    /// Most recent first.
    pub recent: Vec<PathBuf>,
    pub goto_preview_hidden: bool,
    /// The run configurations started, by name, most recent first (the Run
    /// & Debug popup's Recent section, M6).
    pub recent_runs: Vec<String>,
    /// Smart Mode (M7): on unless the lightning button turned it off for
    /// this workspace (Fleet keeps the choice per workspace too).
    pub smart_mode: bool,
    /// The zoom of the text of the split that was active (`zoom.rs`), 1 for
    /// none: the splits are not kept, so the one a workspace opens with
    /// takes it. `editorZoom`, WEEP's own key.
    pub editor_zoom: f32,
}

/// A breakpoint as `layout.json` keeps it (M8): the file relative to the
/// workspace root, the 0-based line, and what the user set on it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SavedBreakpoint {
    pub path: PathBuf,
    pub line: usize,
    pub enabled: bool,
    pub condition: Option<String>,
    pub log_message: Option<String>,
    /// DAP's `hitCondition`, kept as `hitCondition`.
    pub hit_condition: Option<String>,
}

/// The entry's `breakpoints` array.
fn breakpoints_to_json(list: &[SavedBreakpoint]) -> Value {
    Value::Array(
        list.iter()
            .map(|b| {
                let mut o = Map::new();
                // Forward slashes, so a workspace on a shared disk reads the
                // same on every platform.
                let path = b
                    .path
                    .components()
                    .map(|c| c.as_os_str().to_string_lossy())
                    .collect::<Vec<_>>()
                    .join("/");
                o.insert("path".into(), Value::String(path));
                o.insert("line".into(), json!(b.line));
                o.insert("enabled".into(), Value::Bool(b.enabled));
                if let Some(c) = &b.condition {
                    o.insert("condition".into(), Value::String(c.clone()));
                }
                if let Some(l) = &b.log_message {
                    o.insert("logMessage".into(), Value::String(l.clone()));
                }
                if let Some(h) = &b.hit_condition {
                    o.insert("hitCondition".into(), Value::String(h.clone()));
                }
                Value::Object(o)
            })
            .collect(),
    )
}

fn breakpoints_from_json(value: Option<&Value>) -> Vec<SavedBreakpoint> {
    let Some(items) = value.and_then(Value::as_array) else {
        return Vec::new();
    };
    let text = |v: &Value, key: &str| v.get(key).and_then(Value::as_str).map(str::to_string);
    items
        .iter()
        .filter_map(|v| {
            Some(SavedBreakpoint {
                path: PathBuf::from(v.get("path")?.as_str()?),
                line: v.get("line")?.as_u64()? as usize,
                enabled: v.get("enabled").and_then(Value::as_bool).unwrap_or(true),
                condition: text(v, "condition"),
                log_message: text(v, "logMessage"),
                hit_condition: text(v, "hitCondition"),
            })
        })
        .collect()
}

/// M12: the entry's `recentLocations` array (paths relative to the root,
/// with forward slashes as `breakpoints`' are).
fn locations_to_json(list: &[crate::recent_locations::Place]) -> Value {
    Value::Array(
        list.iter()
            .map(|p| {
                let path = p
                    .path
                    .components()
                    .map(|c| c.as_os_str().to_string_lossy())
                    .collect::<Vec<_>>()
                    .join("/");
                json!({"path": path, "line": p.line, "changed": p.changed, "at": p.at})
            })
            .collect(),
    )
}

fn locations_from_json(value: Option<&Value>) -> Vec<crate::recent_locations::Place> {
    let Some(items) = value.and_then(Value::as_array) else {
        return Vec::new();
    };
    items
        .iter()
        .filter_map(|v| {
            Some(crate::recent_locations::Place {
                at: v.get("at").and_then(Value::as_u64).unwrap_or(0),
                ..crate::recent_locations::Place::new(
                    PathBuf::from(v.get("path")?.as_str()?),
                    v.get("line")?.as_u64()? as usize,
                    v.get("changed").and_then(Value::as_bool).unwrap_or(false),
                )
            })
        })
        .collect()
}

/// The name the build tool's choices had in an entry until 2026-12-09,
/// when the cargo-named ids of common things were renamed.
const OLD_BUILD_CHOICES: &str = "cargoFeatures";

/// The entry's build tool's choices: `buildChoices`, else what an older
/// WEEP wrote under [`OLD_BUILD_CHOICES`]. Since 2026-12-22 one value a
/// workspace no more ([`BUILD_CHOICES_BY_TOOL`]): this single value is
/// read only where a build tool has kept none of its own.
fn build_choices(entry: &Value) -> Option<Value> {
    entry
        .get("buildChoices")
        .or_else(|| entry.get(OLD_BUILD_CHOICES))
        .cloned()
}

/// The key of an entry's build tools' choices, one value per build tool by
/// its id (`{"cargo": ..., "pyproject": ...}`): a workspace with projects
/// of two build tools keeps both's between runs.
const BUILD_CHOICES_BY_TOOL: &str = "buildChoicesByTool";

/// The choices of the build tool `tool` in an entry: its own, else the
/// single value an older WEEP kept for whichever build tool spoke last
/// (each build tool's `Project::choices` takes only what it can read).
fn tool_build_choices(entry: &Value, tool: &str) -> Option<Value> {
    entry
        .get(BUILD_CHOICES_BY_TOOL)
        .and_then(|all| all.get(tool))
        .cloned()
        .or_else(|| build_choices(entry))
}

/// The entry with `value` as the choices of the build tool `tool`, the
/// other build tools' left as they are. The older single value stays for
/// the build tools that have none of their own yet.
fn set_tool_build_choices(entry: &mut Value, tool: &str, value: Value) {
    if !entry
        .get(BUILD_CHOICES_BY_TOOL)
        .is_some_and(Value::is_object)
    {
        entry[BUILD_CHOICES_BY_TOOL] = json!({});
    }
    entry[BUILD_CHOICES_BY_TOOL][tool] = value;
    // Carried under the new name (an entry an older WEEP wrote).
    if let Some(old) = entry
        .as_object_mut()
        .and_then(|m| m.remove(OLD_BUILD_CHOICES))
    {
        if entry.get("buildChoices").is_none() {
            entry["buildChoices"] = old;
        }
    }
}

/// The entry's `exceptionBreakpoints` array: `filter`, `label`, `enabled`,
/// and since 2026-12-22 `adapter` (left out when empty, as an older WEEP
/// wrote every entry).
fn exceptions_to_json(list: &[ExceptionBreakpoint]) -> Value {
    Value::Array(
        list.iter()
            .map(|e| {
                let mut v = json!({"filter": e.filter, "label": e.label, "enabled": e.enabled});
                if !e.adapter.is_empty() {
                    v["adapter"] = json!(e.adapter);
                }
                v
            })
            .collect(),
    )
}

fn exceptions_from_json(value: Option<&Value>) -> Vec<ExceptionBreakpoint> {
    let Some(items) = value.and_then(Value::as_array) else {
        return Vec::new();
    };
    items
        .iter()
        .filter_map(|v| {
            let filter = v.get("filter")?.as_str()?.to_string();
            Some(ExceptionBreakpoint {
                adapter: v
                    .get("adapter")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string(),
                label: v
                    .get("label")
                    .and_then(Value::as_str)
                    .map(str::to_string)
                    .unwrap_or_else(|| filter.clone()),
                enabled: v.get("enabled").and_then(Value::as_bool).unwrap_or(false),
                filter,
            })
        })
        .collect()
}

/// Writes `text` to a temporary file beside `path` and renames it over
/// `path`, so a kill mid-write leaves the old file or the new one, never
/// half of one (the session is written while WEEP runs).
pub(crate) fn write_atomically(path: &Path, text: &str) -> std::io::Result<()> {
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(format!(".{}.tmp", std::process::id()));
    let tmp = PathBuf::from(tmp);
    std::fs::write(&tmp, text)?;
    std::fs::rename(&tmp, path).inspect_err(|_| {
        let _ = std::fs::remove_file(&tmp);
    })
}

fn session_json(roots: &[PathBuf]) -> Value {
    Value::Array(
        roots
            .iter()
            .map(|p| Value::String(p.display().to_string()))
            .collect(),
    )
}

/// The roots of a `session.json`; anything else in it is skipped.
fn session_from_json(text: Option<&str>) -> Vec<PathBuf> {
    let value = text.and_then(|t| serde_json::from_str::<Value>(t).ok());
    let Some(Value::Array(items)) = value.as_ref().and_then(|v| v.get("workspaces")) else {
        return Vec::new();
    };
    let mut roots: Vec<PathBuf> = Vec::new();
    for root in items.iter().filter_map(Value::as_str).map(PathBuf::from) {
        if !roots.contains(&root) {
            roots.push(root);
        }
    }
    roots
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

impl Layout {
    /// A fresh Fleet window: the Files island open at 360, the others closed,
    /// the Goto preview shown (Fleet's stored default).
    pub fn fresh() -> Layout {
        use crate::theme::metrics::*;
        Layout {
            left: PanelLayout {
                open: true,
                size: LEFT_PANEL_WIDTH,
            },
            bottom: PanelLayout {
                open: false,
                size: BOTTOM_PANEL_HEIGHT,
            },
            right: PanelLayout {
                open: false,
                size: RIGHT_PANEL_WIDTH,
            },
            tools: [None, None, None],
            recent: Vec::new(),
            goto_preview_hidden: false,
            recent_runs: Vec::new(),
            smart_mode: true,
            editor_zoom: 1.,
        }
    }

    fn file() -> Option<PathBuf> {
        weep_settings::weep_config_dir().map(|d| d.join("layout.json"))
    }

    fn read_all() -> Map<String, Value> {
        Self::file()
            .and_then(|p| std::fs::read_to_string(p).ok())
            .and_then(|t| serde_json::from_str::<Value>(&t).ok())
            .and_then(|v| match v {
                Value::Object(m) => Some(m),
                _ => None,
            })
            .unwrap_or_default()
    }

    pub fn load(root: &Path) -> Layout {
        let all = Self::read_all();
        let Some(entry) = all.get(&root.display().to_string()) else {
            return Layout::fresh();
        };
        let fresh = Layout::fresh();
        let panel = |name: &str, default: PanelLayout| -> PanelLayout {
            let Some(v) = entry.get(name) else {
                return default;
            };
            PanelLayout {
                open: v
                    .get("open")
                    .and_then(Value::as_bool)
                    .unwrap_or(default.open),
                size: v
                    .get("size")
                    .and_then(Value::as_f64)
                    .map(|s| s as f32)
                    .unwrap_or(default.size),
            }
        };
        let recent = entry
            .get("recent")
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter_map(|v| v.as_str().map(PathBuf::from))
                    .collect()
            })
            .unwrap_or_default();
        Layout {
            left: panel("left", fresh.left),
            bottom: panel("bottom", fresh.bottom),
            right: panel("right", fresh.right),
            tools: ["left", "bottom", "right"]
                .map(|name| entry.get(name).and_then(panel_tools_from_json)),
            recent,
            goto_preview_hidden: entry
                .get("gotoPreviewHidden")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            recent_runs: entry
                .get("recentRuns")
                .and_then(Value::as_array)
                .map(|items| {
                    items
                        .iter()
                        .filter_map(|v| v.as_str().map(str::to_string))
                        .collect()
                })
                .unwrap_or_default(),
            smart_mode: entry
                .get("smartMode")
                .and_then(Value::as_bool)
                .unwrap_or(true),
            editor_zoom: entry
                .get("editorZoom")
                .and_then(Value::as_f64)
                .map(|z| {
                    use crate::zoom::{LOCAL_MAX, LOCAL_MIN};
                    (z as f32).clamp(LOCAL_MIN as f32 / 100., LOCAL_MAX as f32 / 100.)
                })
                .unwrap_or(1.),
        }
    }

    pub fn save(&self, root: &Path) {
        let Some(path) = Self::file() else { return };
        let mut all = Self::read_all();
        let entry = self.entry_json(all.get(&root.display().to_string()));
        all.insert(root.display().to_string(), entry);
        Self::write_all(&path, all);
    }

    /// The workspace's entry, keeping what `previous` holds that this
    /// struct does not (the breakpoints and exception breakpoints, M8; the
    /// Cargo tool's feature choices, M9).
    fn entry_json(&self, previous: Option<&Value>) -> Value {
        let panel = |p: PanelLayout, tools: &Option<PanelTools>| {
            let mut v = json!({"open": p.open, "size": p.size});
            if let Some(tools) = tools {
                v["halves"] = panel_tools_json(tools);
                if tools.halves.len() > 1 {
                    // An f32's 0.3 is 0.30000001192092896.
                    v["ratio"] = json!((tools.ratio * 1000.).round() as f64 / 1000.);
                }
            }
            v
        };
        let recent: Vec<Value> = self
            .recent
            .iter()
            .map(|p| Value::String(p.display().to_string()))
            .collect();
        let mut entry = json!({
            "left": panel(self.left, &self.tools[0]),
            "bottom": panel(self.bottom, &self.tools[1]),
            "right": panel(self.right, &self.tools[2]),
            "recent": recent,
            "gotoPreviewHidden": self.goto_preview_hidden,
            "recentRuns": self.recent_runs,
            "smartMode": self.smart_mode,
            "opened": now_secs(),
        });
        if self.editor_zoom != 1. {
            // On whole percents (an f32's 1.2 is 1.2000000476837158).
            entry["editorZoom"] = json!((self.editor_zoom * 100.).round() as f64 / 100.);
        }
        for key in [
            "breakpoints",
            "exceptionBreakpoints",
            "notificationsMuted",
            "sqlConnections",
            "httpEnvironment",
            "databaseTree",
            "recentLocations",
            "bookmarks",
            "workspaceName",
        ] {
            if let Some(b) = previous.and_then(|p| p.get(key)) {
                entry[key] = b.clone();
            }
        }
        // The build tool's choices, under the name they had until
        // 2026-12-09 too.
        if let Some(choices) = previous.and_then(build_choices) {
            entry["buildChoices"] = choices;
        }
        if let Some(by_tool) = previous.and_then(|p| p.get(BUILD_CHOICES_BY_TOOL)) {
            entry[BUILD_CHOICES_BY_TOOL] = by_tool.clone();
        }
        entry
    }

    /// The breakpoints `layout.json` holds for `root` (M8).
    pub fn load_breakpoints(root: &Path) -> Vec<SavedBreakpoint> {
        let all = Self::read_all();
        breakpoints_from_json(
            all.get(&root.display().to_string())
                .and_then(|e| e.get("breakpoints")),
        )
    }

    /// Writes `root`'s breakpoints, leaving the rest of its entry (a root
    /// the file did not know gets a fresh layout beside them).
    pub fn save_breakpoints(root: &Path, list: &[SavedBreakpoint]) {
        Self::save_key(root, "breakpoints", breakpoints_to_json(list));
    }

    /// The exception breakpoints `layout.json` holds for `root` (M8).
    pub fn load_exceptions(root: &Path) -> Vec<ExceptionBreakpoint> {
        let all = Self::read_all();
        exceptions_from_json(
            all.get(&root.display().to_string())
                .and_then(|e| e.get("exceptionBreakpoints")),
        )
    }

    /// Writes `root`'s exception breakpoints, as [`Self::save_breakpoints`].
    pub fn save_exceptions(root: &Path, list: &[ExceptionBreakpoint]) {
        Self::save_key(root, "exceptionBreakpoints", exceptions_to_json(list));
    }

    /// The choices of the build tool `tool` (its id) `layout.json` holds
    /// for `root` (M9's feature choices, since M12 any build tool's, since
    /// 2026-12-22 per build tool, [`tool_build_choices`]); `None` while the
    /// user has chosen none.
    pub fn load_build_choices(root: &Path, tool: &str) -> Option<Value> {
        let all = Self::read_all();
        tool_build_choices(all.get(&root.display().to_string())?, tool)
    }

    /// Writes the choices of the build tool `tool` for `root`, as
    /// [`Self::save_breakpoints`], beside the other build tools' own.
    pub fn save_build_choices(root: &Path, tool: &str, value: Value) {
        Self::edit_entry(root, |entry| set_tool_build_choices(entry, tool, value));
    }

    /// The HTTP client: the environment the workspace's request files run
    /// with (`workspace/http.rs`), its name alone; none for "No Environment".
    pub fn load_http_environment(root: &Path) -> Option<String> {
        Self::read_all()
            .get(&root.display().to_string())
            .and_then(|e| e.get("httpEnvironment"))
            .and_then(Value::as_str)
            .filter(|name| !name.is_empty())
            .map(str::to_string)
    }

    pub fn save_http_environment(root: &Path, name: Option<&str>) {
        Self::save_key(
            root,
            "httpEnvironment",
            name.map_or(Value::Null, |n| Value::String(n.to_string())),
        );
    }

    /// M10: "Mute All Notifications" as the workspace was left with it
    /// (Fleet has no settings key for it; it is kept as the Goto preview's
    /// state is, per workspace).
    pub fn load_notifications_muted(root: &Path) -> bool {
        Self::read_all()
            .get(&root.display().to_string())
            .and_then(|e| e.get("notificationsMuted"))
            .and_then(Value::as_bool)
            .unwrap_or(false)
    }

    pub fn save_notifications_muted(root: &Path, muted: bool) {
        Self::save_key(root, "notificationsMuted", Value::Bool(muted));
    }

    /// The databases pack: the connection each SQL file of `root` runs on
    /// (`workspace/console.rs` reads and writes the value's shape), kept
    /// here and not in the workspace's shared files.
    pub fn load_sql_connections(root: &Path) -> Option<Value> {
        let all = Self::read_all();
        all.get(&root.display().to_string())?
            .get("sqlConnections")
            .cloned()
    }

    pub fn save_sql_connections(root: &Path, value: Value) {
        Self::save_key(root, "sqlConnections", value);
    }

    /// The Database tool's folds and selection (the databases pack).
    pub fn load_database_tree(root: &Path) -> Option<Value> {
        let all = Self::read_all();
        all.get(&root.display().to_string())?
            .get("databaseTree")
            .cloned()
    }

    pub fn save_database_tree(root: &Path, value: Value) {
        Self::save_key(root, "databaseTree", value);
    }

    /// M12: the recent locations `layout.json` holds for `root`, newest
    /// first: `{ "path": relative, "line": 0-based, "changed": bool }`.
    pub fn load_recent_locations(root: &Path) -> Vec<crate::recent_locations::Place> {
        let all = Self::read_all();
        locations_from_json(
            all.get(&root.display().to_string())
                .and_then(|e| e.get("recentLocations")),
        )
    }

    pub fn save_recent_locations(root: &Path, list: &[crate::recent_locations::Place]) {
        Self::save_key(root, "recentLocations", locations_to_json(list));
    }

    /// M12: the workspace's bookmarks (`bookmarks.rs` reads and writes the
    /// array's rows).
    pub fn load_bookmarks(root: &Path) -> Option<Value> {
        let all = Self::read_all();
        all.get(&root.display().to_string())?
            .get("bookmarks")
            .cloned()
    }

    pub fn save_bookmarks(root: &Path, value: Value) {
        Self::save_key(root, "bookmarks", value);
    }

    /// The name "Rename Workspace..." gave `root` (Fleet keeps it with the
    /// recent workspace and shows it in the toolbar and the workspace menu).
    pub fn load_workspace_name(root: &Path) -> Option<String> {
        workspace_name_of(Self::read_all().get(&root.display().to_string()))
    }

    /// None (or an empty name) goes back to the folder's name.
    pub fn save_workspace_name(root: &Path, name: Option<&str>) {
        let name = name.map(str::trim).filter(|n| !n.is_empty());
        Self::save_key(
            root,
            "workspaceName",
            name.map_or(Value::Null, |n| Value::String(n.to_string())),
        );
    }

    fn save_key(root: &Path, name: &str, value: Value) {
        Self::edit_entry(root, |entry| entry[name] = value);
    }

    /// Changes `root`'s entry (a fresh layout for a root the file did not
    /// know) and writes the file.
    fn edit_entry(root: &Path, edit: impl FnOnce(&mut Value)) {
        let Some(path) = Self::file() else { return };
        let mut all = Self::read_all();
        let key = root.display().to_string();
        let mut entry = match all.remove(&key) {
            Some(Value::Object(m)) => Value::Object(m),
            _ => Layout::fresh().entry_json(None),
        };
        edit(&mut entry);
        all.insert(key, entry);
        Self::write_all(&path, all);
    }

    fn write_all(path: &Path, all: Map<String, Value>) {
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        if let Ok(text) = serde_json::to_string_pretty(&Value::Object(all)) {
            if let Err(e) = write_atomically(path, &(text + "\n")) {
                eprintln!("weep: cannot save {}: {e}", path.display());
            }
        }
    }

    pub fn remove_recent(root: &Path) {
        let Some(path) = Self::file() else { return };
        let mut all = Self::read_all();
        if all
            .get_mut(&root.display().to_string())
            .is_some_and(remove_opened)
        {
            Self::write_all(&path, all);
        }
    }

    /// M10: `session.json` beside `layout.json`, the workspaces open when
    /// WEEP last quit (`restoreWorkspacesOnStartup` reopens them).
    fn session_file() -> Option<PathBuf> {
        weep_settings::weep_config_dir().map(|d| d.join("session.json"))
    }

    pub fn save_session(roots: &[PathBuf]) {
        let Some(path) = Self::session_file() else {
            return;
        };
        let mut all = Map::new();
        all.insert("workspaces".into(), session_json(roots));
        Self::write_all(&path, all);
    }

    /// The last session's workspaces still on disk, in the order they opened.
    pub fn session() -> Vec<PathBuf> {
        let text = Self::session_file().and_then(|p| std::fs::read_to_string(p).ok());
        session_from_json(text.as_deref())
            .into_iter()
            .filter(|p| p.is_dir())
            .collect()
    }

    pub fn recent_workspaces(except: Option<&Path>) -> Vec<Recent> {
        let home = crate::open_path::home();
        recent_rows(&Self::read_all(), except, home.as_deref(), Path::is_dir)
    }

    /// `clear-recents` (Open Recent's "Clear Menu"): no workspace is a
    /// recent one any more; each keeps the rest of its entry (panels,
    /// breakpoints, name) and is recent again once it is opened.
    pub fn clear_recent_workspaces() {
        let Some(path) = Self::file() else { return };
        let mut all = Self::read_all();
        if forget_opened(&mut all) {
            Self::write_all(&path, all);
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Recent {
    pub name: String,
    pub path: String,
    pub root: PathBuf,
}

fn recent_rows(
    all: &Map<String, Value>,
    except: Option<&Path>,
    home: Option<&Path>,
    exists: impl Fn(&Path) -> bool,
) -> Vec<Recent> {
    recent_roots(all)
        .into_iter()
        .filter(|root| Some(root.as_path()) != except && exists(root))
        .map(|root| {
            let name =
                workspace_name_of(all.get(&root.display().to_string())).unwrap_or_else(|| {
                    root.file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_else(|| root.display().to_string())
                });
            Recent {
                name,
                path: tilde_path(&root, home),
                root,
            }
        })
        .collect()
}

/// `path` with the home folder written `~`, as Fleet's rows print it.
fn tilde_path(path: &Path, home: Option<&Path>) -> String {
    if let Some(home) = home.filter(|h| !h.as_os_str().is_empty()) {
        if path == home {
            return "~".into();
        }
        if let Ok(rest) = path.strip_prefix(home) {
            return format!("~{}{}", std::path::MAIN_SEPARATOR, rest.display());
        }
    }
    path.display().to_string()
}

/// The roots of `all` with an `opened` stamp, the latest first.
fn recent_roots(all: &Map<String, Value>) -> Vec<PathBuf> {
    let mut roots: Vec<(u64, PathBuf)> = all
        .iter()
        .filter_map(|(root, v)| {
            let opened = v.get("opened").and_then(Value::as_u64)?;
            Some((opened, PathBuf::from(root)))
        })
        .collect();
    roots.sort_by_key(|a| std::cmp::Reverse(a.0));
    roots.into_iter().map(|(_, p)| p).collect()
}

fn remove_opened(entry: &mut Value) -> bool {
    entry
        .as_object_mut()
        .is_some_and(|fields| fields.remove("opened").is_some())
}

fn forget_opened(all: &mut Map<String, Value>) -> bool {
    let mut changed = false;
    for entry in all.values_mut() {
        changed |= remove_opened(entry);
    }
    changed
}

fn workspace_name_of(entry: Option<&Value>) -> Option<String> {
    entry?
        .get("workspaceName")?
        .as_str()
        .map(str::trim)
        .filter(|n| !n.is_empty())
        .map(str::to_string)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remove_from_recents_keeps_the_workspace_and_its_neighbours() {
        let saved =
            json!({"workspaceName":"Personal","breakpoints":[{"line":8}],"left":{"size":210}});
        let mut all = Map::new();
        all.insert("/a".into(), saved.clone());
        all["/a"]["opened"] = json!(5);
        all.insert("/b".into(), json!({"opened": 4}));
        assert!(all.get_mut("/a").is_some_and(remove_opened));
        assert_eq!(recent_roots(&all), [PathBuf::from("/b")]);
        assert_eq!(all["/a"], saved);
        assert!(!all.get_mut("/a").is_some_and(remove_opened));
    }

    #[test]
    fn clearing_the_recents_keeps_the_entries() {
        let mut all = Map::new();
        all.insert("/a".into(), json!({"opened": 5, "smartMode": true}));
        all.insert("/b".into(), json!({"opened": 9}));
        assert_eq!(
            recent_roots(&all),
            [PathBuf::from("/b"), PathBuf::from("/a")]
        );
        assert!(forget_opened(&mut all));
        assert!(recent_roots(&all).is_empty());
        assert_eq!(all["/a"], json!({"smartMode": true}));
        assert!(!forget_opened(&mut all));
    }

    #[test]
    fn paths_under_the_home_start_with_a_tilde() {
        let home = PathBuf::from("/home/u");
        let sep = std::path::MAIN_SEPARATOR;
        assert_eq!(
            tilde_path(&home.join("Downloads").join("paper-01"), Some(&home)),
            format!("~{sep}Downloads{sep}paper-01")
        );
        assert_eq!(tilde_path(&home, Some(&home)), "~");
        // A sibling whose name starts like the home is not under it.
        let other = PathBuf::from("/home/user2/x");
        assert_eq!(tilde_path(&other, Some(&home)), other.display().to_string());
        assert_eq!(tilde_path(&other, None), other.display().to_string());
    }

    #[test]
    fn recent_projects_keep_custom_names_and_only_omit_the_current_one_in_menus() {
        let home = PathBuf::from("/home/u");
        let a = home.join("a");
        let b = home.join("repos").join("b");
        let c = PathBuf::from("/tmp/c");
        let mut all = Map::new();
        all.insert(a.display().to_string(), json!({"opened":3}));
        all.insert(b.display().to_string(), json!({"opened":2}));
        all.insert(
            c.display().to_string(),
            json!({"opened":1,"workspaceName":"scratch"}),
        );
        all.insert("/gone".into(), json!({"opened":4}));
        let exists = |root: &Path| root != Path::new("/gone");
        let rows = recent_rows(&all, Some(&a), Some(&home), exists);
        let sep = std::path::MAIN_SEPARATOR;
        assert_eq!(
            rows,
            vec![
                Recent {
                    name: "b".into(),
                    path: format!("~{sep}repos{sep}b"),
                    root: b,
                },
                Recent {
                    name: "scratch".into(),
                    path: c.display().to_string(),
                    root: c,
                },
            ]
        );
        assert_eq!(recent_rows(&all, None, None, exists)[0].root, a);
        assert!(recent_rows(&all, None, None, |_| false).is_empty());
    }

    #[test]
    fn a_workspace_name_is_read_only_when_given() {
        let entry = json!({"workspaceName": "  paper  "});
        assert_eq!(workspace_name_of(Some(&entry)).as_deref(), Some("paper"));
        assert_eq!(
            workspace_name_of(Some(&json!({"workspaceName": " "}))),
            None
        );
        assert_eq!(
            workspace_name_of(Some(&json!({"workspaceName": null}))),
            None
        );
        assert_eq!(workspace_name_of(Some(&json!({}))), None);
        assert_eq!(workspace_name_of(None), None);
    }

    #[test]
    fn a_session_round_trips_once_per_root() {
        let roots = vec![PathBuf::from("/w/a"), PathBuf::from("/w/b")];
        let text = json!({"workspaces": session_json(&roots)}).to_string();
        assert_eq!(session_from_json(Some(&text)), roots);
        let doubled = r#"{"workspaces": ["/w/a", 3, "/w/a", "/w/c"]}"#;
        assert_eq!(
            session_from_json(Some(doubled)),
            vec![PathBuf::from("/w/a"), PathBuf::from("/w/c")]
        );
        assert!(session_from_json(Some("not json")).is_empty());
        assert!(session_from_json(None).is_empty());
    }

    #[test]
    fn a_file_is_replaced_whole() {
        let dir = std::env::temp_dir().join(format!("weep-layout-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("session.json");
        write_atomically(&path, "one\n").unwrap();
        write_atomically(&path, "two\n").unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "two\n");
        // The temporary file was renamed, not left beside it.
        let names: Vec<_> = std::fs::read_dir(&dir).unwrap().flatten().collect();
        assert_eq!(names.len(), 1);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    fn saved() -> Vec<SavedBreakpoint> {
        vec![
            SavedBreakpoint {
                path: PathBuf::from("src").join("main.rs"),
                line: 0,
                enabled: true,
                condition: None,
                log_message: None,
                hit_condition: None,
            },
            SavedBreakpoint {
                path: PathBuf::from("Cargo.toml"),
                line: 41,
                enabled: false,
                condition: Some("i > 3".into()),
                log_message: Some("i = {i}".into()),
                hit_condition: Some("3".into()),
            },
        ]
    }

    #[test]
    fn breakpoints_round_trip() {
        let json = breakpoints_to_json(&saved());
        assert_eq!(json[0]["path"], "src/main.rs");
        assert_eq!(json[1]["logMessage"], "i = {i}");
        assert_eq!(json[1]["hitCondition"], "3");
        assert!(json[0].get("condition").is_none());
        assert!(json[0].get("hitCondition").is_none());
        let text = serde_json::to_string(&json).unwrap();
        let back: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(breakpoints_from_json(Some(&back)), saved());
    }

    #[test]
    fn unreadable_breakpoints_are_skipped() {
        let json = json!([{"path": "a.rs"}, {"line": 2}, {"path": "b.rs", "line": 2}]);
        let back = breakpoints_from_json(Some(&json));
        assert_eq!(back.len(), 1);
        assert!(back[0].enabled);
        assert!(breakpoints_from_json(None).is_empty());
    }

    fn exceptions() -> Vec<ExceptionBreakpoint> {
        vec![
            ExceptionBreakpoint {
                adapter: String::new(),
                filter: "rust_panic".into(),
                label: "Rust: on panic".into(),
                enabled: true,
            },
            ExceptionBreakpoint {
                adapter: "lldb-dap".into(),
                filter: "cpp_throw".into(),
                label: "C++: on throw".into(),
                enabled: false,
            },
        ]
    }

    #[test]
    fn exception_breakpoints_round_trip() {
        let json = exceptions_to_json(&exceptions());
        assert_eq!(json[0]["filter"], "rust_panic");
        let text = serde_json::to_string(&json).unwrap();
        let back: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(exceptions_from_json(Some(&back)), exceptions());
        // A row without a label shows its filter; one without a filter is skipped.
        let back = exceptions_from_json(Some(&json!([{"filter": "x"}, {"label": "y"}])));
        assert_eq!(back.len(), 1);
        assert_eq!(back[0].label, "x");
        assert!(!back[0].enabled);
    }

    #[test]
    fn saving_the_layout_keeps_the_breakpoints() {
        let previous = json!({
            "left": {},
            "breakpoints": breakpoints_to_json(&saved()),
            "exceptionBreakpoints": exceptions_to_json(&exceptions()),
            "buildChoices": {"all": false, "enabled": ["serde"]},
            "notificationsMuted": true,
            "httpEnvironment": "dev",
        });
        let entry = Layout::fresh().entry_json(Some(&previous));
        // The HTTP client's chosen environment is kept too.
        assert_eq!(entry.get("httpEnvironment"), Some(&json!("dev")));
        // M9: the build tool's choices are kept as they are.
        assert_eq!(entry.get("buildChoices"), previous.get("buildChoices"));
        // M10: so is the notifications' mute.
        assert_eq!(entry.get("notificationsMuted"), Some(&Value::Bool(true)));
        assert_eq!(breakpoints_from_json(entry.get("breakpoints")), saved());
        assert_eq!(
            exceptions_from_json(entry.get("exceptionBreakpoints")),
            exceptions()
        );
        assert!(Layout::fresh()
            .entry_json(None)
            .get("breakpoints")
            .is_none());
    }

    /// The panels' tools come back as they were; an entry without them (an
    /// older WEEP's) leaves the panel its own.
    #[test]
    fn the_panels_tools_round_trip() {
        let half = |tools: &[&str], active| HalfTools {
            tools: tools.iter().map(|t| t.to_string()).collect(),
            active,
        };
        let left = PanelTools {
            halves: vec![half(&["files", "todo"], 1), half(&["tests"], 0)],
            ratio: 0.3,
        };
        let bottom = PanelTools {
            halves: vec![half(&[], 0)],
            ratio: 0.5,
        };
        let layout = Layout {
            tools: [Some(left.clone()), Some(bottom.clone()), None],
            ..Layout::fresh()
        };
        let entry = layout.entry_json(None);
        assert_eq!(entry["left"]["ratio"], json!(0.3));
        assert_eq!(panel_tools_from_json(&entry["left"]), Some(left));
        assert_eq!(panel_tools_from_json(&entry["bottom"]), Some(bottom));
        assert_eq!(panel_tools_from_json(&entry["right"]), None);
        let odd = json!({"halves": [{"tools": ["files", 3], "active": 9}]});
        assert_eq!(
            panel_tools_from_json(&odd).unwrap().halves,
            vec![half(&["files"], 0)]
        );
        assert_eq!(panel_tools_from_json(&json!({"halves": []})), None);
    }

    #[test]
    fn a_tab_that_cannot_come_back_leaves_no_hole() {
        let kept = |halves: &[(Vec<Option<&str>>, usize)]| kept_tools(halves, 0.4);
        // The run between the two goes, the tab after it is shown.
        let (tools, open) = kept(&[(vec![Some("terminal"), None, Some("problems")], 1)]);
        assert_eq!(tools.halves[0].tools, ["terminal", "problems"]);
        assert_eq!(tools.halves[0].active, 1);
        assert!(open);
        // The last one shown gone: the one before it.
        let (tools, _) = kept(&[(vec![Some("terminal"), None], 1)]);
        assert_eq!(tools.halves[0].active, 0);
        // A half with a docked file alone goes; an empty one stays.
        let (tools, _) = kept(&[(vec![None], 0), (vec![Some("git")], 0)]);
        assert_eq!(tools.halves.len(), 1);
        let (tools, _) = kept(&[(vec![], 0), (vec![Some("git")], 0)]);
        assert_eq!(tools.halves.len(), 2);
        // Nothing left of what it showed: shut. Empty before: as it was.
        let (tools, open) = kept(&[(vec![None], 0)]);
        assert_eq!((tools.halves.len(), open), (1, false));
        assert!(kept(&[(vec![], 0)]).1);
    }

    /// A split's zoom (`zoom.rs`) is kept only away from 100 %.
    #[test]
    fn the_editor_zoom_is_written_only_when_zoomed() {
        let entry = Layout::fresh().entry_json(None);
        assert!(entry.get("editorZoom").is_none());
        let zoomed = Layout {
            editor_zoom: 1.2,
            ..Layout::fresh()
        };
        assert_eq!(zoomed.entry_json(None)["editorZoom"], json!(1.2));
    }

    /// 2026-12-09: `cargoFeatures` became `buildChoices`; an entry an older
    /// WEEP wrote keeps its choices, read and carried under the new name.
    #[test]
    fn the_old_name_of_the_build_choices_still_loads() {
        let choices = json!({"all": false, "enabled": ["serde"]});
        let old = json!({"left": {}, "cargoFeatures": choices});
        assert_eq!(build_choices(&old), Some(choices.clone()));
        let entry = Layout::fresh().entry_json(Some(&old));
        assert_eq!(entry.get("buildChoices"), Some(&choices));
        assert!(entry.get("cargoFeatures").is_none());
        // Both: the new name's wins.
        let both = json!({"cargoFeatures": {"all": true}, "buildChoices": choices});
        assert_eq!(build_choices(&both), Some(choices));
        assert_eq!(build_choices(&json!({})), None);
    }

    /// 2026-12-22: the choices kept per build tool, so a workspace with a
    /// Rust and a Python project keeps both's; the single value an older
    /// WEEP kept is read by a build tool with none of its own, never lost.
    #[test]
    fn each_build_tool_keeps_its_own_choices() {
        let cargo = json!({"all": false, "enabled": ["serde"]});
        let python = json!({"pyproject": {".": {"extras": ["web"], "groups": []}}});
        let npm = json!({"web": {"scripts": []}});
        // An older WEEP's entry: one value (cargo's, the last to speak).
        let mut entry = json!({"left": {}, "buildChoices": cargo});
        assert_eq!(tool_build_choices(&entry, "cargo"), Some(cargo.clone()));
        assert_eq!(tool_build_choices(&entry, "pyproject"), Some(cargo.clone()));
        // Python's choice is kept, and cargo's is not lost by it.
        set_tool_build_choices(&mut entry, "pyproject", python.clone());
        assert_eq!(
            tool_build_choices(&entry, "pyproject"),
            Some(python.clone())
        );
        assert_eq!(tool_build_choices(&entry, "cargo"), Some(cargo.clone()));
        // Cargo's and npm's keep theirs beside it.
        set_tool_build_choices(&mut entry, "cargo", json!({"all": true}));
        set_tool_build_choices(&mut entry, "npm", npm.clone());
        assert_eq!(
            tool_build_choices(&entry, "cargo"),
            Some(json!({"all": true}))
        );
        assert_eq!(tool_build_choices(&entry, "npm"), Some(npm.clone()));
        assert_eq!(
            tool_build_choices(&entry, "pyproject"),
            Some(python.clone())
        );
        // The joined tree: Go's `gomod` (no choices of its own yet) keys
        // its value beside them and leaves theirs.
        set_tool_build_choices(&mut entry, "gomod", json!({}));
        assert_eq!(tool_build_choices(&entry, "gomod"), Some(json!({})));
        assert_eq!(tool_build_choices(&entry, "npm"), Some(npm.clone()));
        assert_eq!(
            tool_build_choices(&entry, "pyproject"),
            Some(python.clone())
        );
        // A layout saved again carries them all.
        let again = Layout::fresh().entry_json(Some(&entry));
        assert_eq!(tool_build_choices(&again, "pyproject"), Some(python));
        assert_eq!(tool_build_choices(&again, "npm"), Some(npm));
        assert_eq!(
            tool_build_choices(&again, "cargo"),
            Some(json!({"all": true}))
        );
        // An entry with the oldest name: carried under `buildChoices` on
        // the first write.
        let mut oldest = json!({"cargoFeatures": cargo});
        set_tool_build_choices(&mut oldest, "pyproject", json!(null));
        assert!(oldest.get(OLD_BUILD_CHOICES).is_none());
        assert_eq!(tool_build_choices(&oldest, "cargo"), Some(cargo));
        assert_eq!(tool_build_choices(&json!({}), "cargo"), None);
    }
}
