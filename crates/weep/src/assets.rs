//! What the binary carries: the icons, the two font families and the
//! bundled themes and keymap.
//!
//! Icons come from three places, all drawn on a 16-unit grid with 1 px
//! strokes so they mix in one toolbar: JetBrains' Apache-licensed `expui`
//! set (`assets/icons/expui`, each file with its own copyright header),
//! WEEP's own drawings (`assets/icons/weep`) and the logo from Noto
//! Emoji (`assets/icons/noto`, Apache-licensed too). gpui's `svg` paints an SVG as a
//! mask in the current text colour, so most icons are monochrome; the toolbar's
//! logo (`toolbar::logo`) and the coloured file-type icons (`COLOUR_ICONS`) are
//! drawn as images, in their own colours. The fonts are Inter
//! and JetBrains Mono, both SIL OFL, the two faces Fleet's UI and editor use.

use anyhow::Result;
use gpui::{
    img, px, svg, AnyElement, App, AssetSource, Hsla, ImageSource, InteractiveElement,
    Interactivity, IntoElement, RenderImage, SharedString, StyleRefinement, Styled, Svg, Window,
};
use std::borrow::Cow;
use std::sync::Arc;

pub struct Assets;

macro_rules! bundle {
    ($($path:literal),* $(,)?) => {
        const FILES: &[(&str, &[u8])] = &[
            $(($path, include_bytes!(concat!("../assets/", $path)))),*
        ];
    };
}

bundle!(
    // The toolbar's logo, in colour (`toolbar::logo`, through `img`).
    "icons/noto/logo-toolbar.svg",
    // The toolbar's main menu and search, fitted to Fleet's ink (2026-12-09).
    "icons/weep/menu.svg",
    "icons/weep/search.svg",
    "icons/weep/lightning-filled.svg",
    "icons/weep/panel-left.svg",
    "icons/weep/folder.svg", // M10: the startup page's outlined folder
    "icons/weep/panel-bottom.svg",
    "icons/weep/panel-right.svg",
    // The toggles of an open panel: Fleet stripes the panel's band.
    "icons/weep/panel-left-open.svg",
    "icons/weep/panel-bottom-open.svg",
    "icons/weep/panel-right-open.svg",
    "icons/weep/grid.svg",
    "icons/weep/terminal.svg",
    "icons/weep/user-add.svg",
    "icons/weep/git-branch.svg",
    "icons/weep/git-dot.svg",
    "icons/weep/git-plus.svg",
    "icons/weep/git-minus.svg",
    "icons/weep/switch-branch.svg",
    "icons/weep/caption-minimize.svg",
    "icons/weep/caption-maximize.svg",
    "icons/weep/caption-restore.svg",
    "icons/weep/caption-close.svg",
    "icons/weep/open-tool.svg",
    "icons/weep/breakpoint.svg",
    "icons/weep/console.svg",
    "icons/weep/diff.svg",
    "icons/weep/revert-change.svg",
    "icons/weep/reset.svg",
    "icons/weep/snapshot.svg",
    "icons/weep/preview.svg",
    "icons/weep/check.svg",
    "icons/weep/warning-filled.svg",
    "icons/weep/arrow-up.svg",
    "icons/weep/arrow-down.svg",
    // A Markdown table's toolbar (`editor/md_table.rs`, WEEP's own drawings
    // but for the expui select and delete).
    "icons/weep/arrow-left.svg",
    "icons/weep/arrow-right.svg",
    "icons/weep/table-column-before.svg",
    "icons/weep/table-column-after.svg",
    "icons/weep/table-row-above.svg",
    "icons/weep/table-row-below.svg",
    "icons/weep/align-left.svg",
    "icons/weep/align-center.svg",
    "icons/weep/align-right.svg",
    "icons/expui/actions/inSelection.svg",
    // A Markdown selection's toolbar (`editor/md_select.rs`, WEEP's own
    // drawings).
    "icons/weep/md-code.svg",
    "icons/weep/md-link.svg",
    "icons/weep/list-bullet.svg",
    "icons/weep/list-numbered.svg",
    "icons/weep/list-task.svg",
    "icons/weep/match-case.svg",
    "icons/weep/whole-word.svg",
    "icons/weep/regex.svg",
    "icons/weep/sliders.svg",
    // M10 (search-forms): the Search tool's outlined sliders and folder, and
    // the Notifications popup's crossed bell (WEEP's own drawings).
    "icons/weep/sliders-outline.svg",
    "icons/weep/search-context.svg",
    "icons/weep/open-in-panel.svg",
    "icons/weep/replace-text.svg",
    "icons/weep/keyboard.svg", // the settings menu and the Keymap tab
    "icons/weep/sort-precedence.svg", // the Keymap table's Sort by Precedence
    "icons/weep/theme.svg",    // the settings menu
    "icons/weep/configure-workspace.svg", // the settings menu
    "icons/weep/menu-chevron.svg", // a submenu row's ›
    "icons/weep/folder-outline.svg",
    "icons/weep/notifications-off.svg",
    "icons/weep/circle.svg",
    "icons/weep/exclamation.svg",
    "icons/weep/run-gutter.svg",
    // A soft wrap's marks (`editor/wrap_marks.rs`, WEEP's own drawings).
    "icons/weep/wrap-end.svg",
    "icons/weep/wrap-start.svg",
    // M8 (batch 13): the toolbar's Run & Debug button, outlined as Fleet draws it.
    "icons/weep/run-outline.svg",
    // M8: the Debug tool's watch rows (Fleet's `debugger-nodes/watch`).
    "icons/weep/watch.svg",
    // The zoom indicator's minus, beside expui's `add` (`zoom.rs`).
    "icons/weep/minus.svg",
    // M9: the Rust tools' own marks (`rust_tools.rs`).
    "icons/weep/tests.svg",
    "icons/weep/hierarchy.svg",
    "icons/weep/cargo.svg",
    // The web pack: npm's kind of project in the build tool's tool.
    "icons/weep/npm.svg",
    // C and C++: CMake's projects in the build tool's tool.
    "icons/weep/cmake.svg",
    // The C# and F# pack's rung 5: .NET's solutions in the build tool's tool.
    "icons/weep/dotnet.svg",
    "icons/weep/coverage.svg",
    "icons/weep/memory.svg",
    "icons/weep/disassembly.svg",
    "icons/weep/stacks.svg",
    // The databases pack: the Database tool's marks (`database_tool.rs`).
    "icons/weep/database.svg",
    // The Docker tool's container and image (`docker_tool.rs`), WEEP's own.
    "icons/weep/docker.svg",
    "icons/weep/layers.svg",
    "icons/weep/table.svg",
    "icons/weep/column.svg",
    "icons/weep/key.svg",
    // The data grid's last-page button (`data_grid.rs`).
    "icons/weep/last-page.svg",
    // M9: the gutter's marks (`editor/annotate.rs`).
    "icons/weep/mark-implemented.svg",
    "icons/weep/mark-implementing.svg",
    "icons/weep/mark-recursive.svg",
    // M8: the floating debug panel's pause, restart, step over and last
    // button, drawn to batch 13's shot (`debug_panel.rs`).
    "icons/weep/debug-pause.svg",
    "icons/weep/debug-restart.svg",
    "icons/weep/debug-step-over.svg",
    "icons/weep/debug-output.svg",
    // M8: the empty Debug tool's bug, drawn to the twenty-fourth pass's shot.
    "icons/weep/bug.svg",
    // WEEP's own outlines for the file types the expui set lacks (`file_icon`):
    // Fleet's React atom for both `.jsx` and `.tsx`, and the web pack's
    // step 7's components, a letter each.
    "icons/weep/file-react.svg",
    "icons/weep/file-svelte.svg",
    "icons/weep/file-astro.svg",
    // The Python pack: a P with a small y, WEEP's own outline (the build
    // tool's tool; a Python file shows the expui set's icon).
    "icons/weep/file-python.svg",
    // The C# and F# pack: a C and an F, each with a sharp, WEEP's own
    // outlines (no Fleet or Rider drawing; the expui set has none).
    "icons/weep/file-csharp.svg",
    "icons/weep/file-fsharp.svg",
    // Razor and Blazor: an @, WEEP's own outline.
    "icons/weep/file-razor.svg",
    // The Go pack: a G and an o, WEEP's own outline (no Fleet or GoLand
    // drawing; the expui set has none).
    "icons/weep/file-go.svg",
    // The Java and Kotlin pack: a J, a K, and a G with a small y for
    // Groovy, WEEP's own outlines (no Fleet or IntelliJ drawing).
    "icons/weep/file-java.svg",
    "icons/weep/file-kotlin.svg",
    "icons/weep/file-groovy.svg",
    // The HTTP client: a request going out and its response coming back,
    // two arrows, WEEP's own outline (no IDE's drawing; the expui set's
    // own is not taken).
    "icons/weep/file-http.svg",
    // jig: a j whose tail holds a prompt's chevron, WEEP's own outline.
    "icons/weep/file-jig.svg",
    "icons/weep/file-text.svg",
    "icons/expui/general/menu.svg",
    "icons/expui/general/search.svg",
    "icons/expui/general/settings.svg",
    "icons/expui/general/chevronDown.svg",
    "icons/expui/general/chevronRight.svg",
    "icons/expui/general/chevronUp.svg",
    "icons/expui/general/chevronLeft.svg",
    "icons/expui/general/closeSmall.svg",
    "icons/expui/general/close.svg",
    "icons/expui/general/add.svg",
    "icons/expui/general/moreHorizontal.svg",
    "icons/expui/general/moreVertical.svg",
    "icons/expui/general/splitVertically.svg",
    // The Markdown preview's layouts (`workspace/markdown.rs`).
    "icons/expui/general/splitHorizontally.svg",
    "icons/weep/preview-only.svg",
    // `weep.editor.corner` "ide": the text-only layout toggle and the typo counter.
    "icons/weep/text-only.svg",
    // The IDEs' proofreading icons, in their own colours (`COLOUR_ICONS`).
    "icons/expui/general/inspections/inspectionsTypos.svg",
    "icons/expui/general/inspections/inspectionsTypos_dark.svg",
    "icons/expui/general/inspections/inspectionsGrammar.svg",
    "icons/expui/general/inspections/inspectionsGrammar_dark.svg",
    "icons/expui/grazie/styleSuggestion.svg",
    "icons/expui/grazie/styleSuggestion_dark.svg",
    "icons/weep/typo.svg",
    "icons/weep/grammar.svg",       // a proofreader's grammar errors
    "icons/weep/style.svg",         // and its style suggestions
    "icons/weep/badge-diamond.svg", // a constant's badge in the symbol rows
    "icons/expui/general/copy.svg",
    "icons/expui/general/export.svg", // the data grid's Export to CSV
    "icons/expui/general/edit.svg",
    "icons/expui/general/delete.svg",
    "icons/expui/general/filter.svg",
    "icons/expui/general/collapseAll.svg",
    "icons/expui/general/expandAll.svg",
    "icons/expui/general/refresh.svg",
    "icons/expui/general/undo.svg",
    "icons/expui/general/redo.svg",
    "icons/expui/general/pin.svg",
    "icons/expui/general/locked.svg",
    // M10: the big-file empty state's error circle (`file_states.rs`).
    "icons/expui/status/errorOutline.svg",
    "icons/expui/status/infoOutline.svg",
    "icons/expui/general/show.svg",
    "icons/expui/general/hide.svg",
    "icons/expui/general/user.svg",
    "icons/expui/general/history.svg",
    "icons/expui/general/layout.svg",
    "icons/expui/general/questionMark.svg",
    "icons/expui/run/run.svg",
    "icons/expui/run/debug.svg",
    "icons/expui/run/stop.svg",
    "icons/expui/run/rerun.svg",
    "icons/expui/run/restart.svg",
    // M8: the floating debug panel's buttons (agent E).
    "icons/expui/run/resume.svg",
    "icons/expui/run/pause.svg",
    "icons/expui/run/stepOver.svg",
    "icons/expui/run/stepInto.svg",
    "icons/expui/run/stepOut.svg",
    // M8: the Breakpoints tool's exception breakpoints (agent A).
    "icons/expui/breakpoints/breakpointException.svg",
    "icons/expui/breakpoints/breakpointExceptionDisabled.svg",
    "icons/expui/actions/lightning.svg",
    "icons/expui/actions/replace.svg",
    "icons/expui/toolwindows/notifications.svg",
    "icons/expui/toolwindows/problems.svg",
    "icons/expui/toolwindows/find.svg",
    "icons/expui/toolwindows/project.svg",
    "icons/expui/toolwindows/structure.svg",
    "icons/expui/toolwindows/vcs.svg",
    "icons/expui/toolwindows/commit.svg",
    "icons/expui/toolwindows/build.svg",
    "icons/expui/toolwindows/todo.svg", // M12: the TODO tool
    "icons/expui/nodes/folder.svg",
    "icons/expui/nodes/module.svg",
    "icons/expui/nodes/symlink.svg",
    "icons/expui/nodes/unknown.svg",
    // The Plugins tab: its tab and the gear's row, and a pack's picture.
    "icons/expui/nodes/plugin.svg",
    "icons/expui/nodes/pluginLogo.svg",
    // M7: the completion rows' kind icons and the problems widget's
    // weak-warning icon.
    "icons/expui/nodes/function.svg",
    "icons/expui/nodes/method.svg",
    "icons/expui/nodes/field.svg",
    "icons/expui/nodes/property.svg",
    "icons/expui/nodes/variable.svg",
    "icons/expui/nodes/class.svg",
    "icons/expui/nodes/interface.svg",
    "icons/expui/nodes/enum.svg",
    "icons/expui/nodes/constant.svg",
    "icons/expui/nodes/parameter.svg",
    "icons/expui/nodes/tag.svg",
    "icons/expui/status/warningOutline.svg",
    "icons/expui/fileTypes/toml.svg",
    "icons/expui/fileTypes/json.svg",
    "icons/expui/fileTypes/markdown.svg",
    "icons/expui/fileTypes/text.svg",
    "icons/expui/fileTypes/yaml.svg",
    "icons/expui/fileTypes/html.svg",
    "icons/expui/fileTypes/css.svg",
    "icons/expui/fileTypes/javaScript.svg",
    "icons/expui/fileTypes/typeScript.svg",
    "icons/expui/fileTypes/shell.svg",
    "icons/expui/fileTypes/archive.svg",
    "icons/expui/fileTypes/image.svg",
    "icons/expui/fileTypes/xml.svg",
    "icons/expui/fileTypes/gitignore.svg",
    "icons/expui/fileTypes/unknown.svg",
    "icons/expui/fileTypes/anyType.svg",
    "icons/expui/fileTypes/config.svg",
    "icons/expui/fileTypes/properties.svg",
    "icons/expui/fileTypes/csv.svg",
    "icons/expui/fileTypes/sql.svg",
    "icons/expui/fileTypes/font.svg",
    "icons/expui/fileTypes/docker.svg",
    // The file-type icons drawn in their own colours (`COLOUR_ICONS`), each
    // with the expui set's dark variant beside it where the set has one.
    "icons/expui/fileTypes/c.svg",
    "icons/expui/fileTypes/cpp.svg",
    "icons/expui/fileTypes/h.svg",
    "icons/expui/fileTypes/editorConfig.svg",
    "icons/expui/fileTypes/vue.svg",
    "icons/expui/fileTypes/toml_dark.svg",
    "icons/expui/fileTypes/json_dark.svg",
    "icons/expui/fileTypes/markdown_dark.svg",
    "icons/expui/fileTypes/yaml_dark.svg",
    "icons/expui/fileTypes/html_dark.svg",
    "icons/expui/fileTypes/javaScript_dark.svg",
    "icons/expui/fileTypes/typeScript_dark.svg",
    "icons/expui/fileTypes/shell_dark.svg",
    "icons/expui/fileTypes/archive_dark.svg",
    "icons/expui/fileTypes/image_dark.svg",
    "icons/expui/fileTypes/xml_dark.svg",
    "icons/expui/fileTypes/properties_dark.svg",
    "icons/expui/fileTypes/csv_dark.svg",
    "icons/expui/fileTypes/sql_dark.svg",
    "icons/expui/fileTypes/font_dark.svg",
    "icons/expui/fileTypes/docker_dark.svg",
    "icons/expui/fileTypes/c_dark.svg",
    "icons/expui/fileTypes/cpp_dark.svg",
    "icons/expui/fileTypes/h_dark.svg",
    "icons/expui/fileTypes/editorConfig_dark.svg",
    "icons/expui/python/python.svg",
    "icons/expui/python/python_dark.svg",
    // Rust's gear, one shape in one fill: drawn as a mask, as Fleet's is.
    "icons/expui/language/rust.svg",
    "icons/expui/status/error.svg",
    "icons/expui/status/warning.svg",
    "icons/expui/status/info.svg",
    "icons/expui/status/success.svg",
    "icons/expui/gutter/bookmark.svg",
    "icons/expui/gutter/fold.svg",
    "icons/expui/gutter/unfold.svg",
);

impl AssetSource for Assets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        Ok(FILES
            .iter()
            .find(|(p, _)| *p == path)
            .map(|(_, bytes)| Cow::Borrowed(*bytes)))
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        Ok(FILES
            .iter()
            .filter(|(p, _)| p.starts_with(path))
            .map(|(p, _)| SharedString::from(*p))
            .collect())
    }
}

#[cfg(target_os = "windows")]
pub const UI_FONT: &str = "Inter Variable Text";
#[cfg(not(target_os = "windows"))]
pub const UI_FONT: &str = "Inter";
pub const MONO_FONT: &str = "JetBrains Mono";

pub fn fonts() -> Vec<Cow<'static, [u8]>> {
    #[cfg(target_os = "windows")]
    let ui: &[&[u8]] = &[
        include_bytes!("../assets/fonts/InterVariable.ttf"),
        include_bytes!("../assets/fonts/InterVariable-Italic.ttf"),
    ];
    #[cfg(not(target_os = "windows"))]
    let ui: &[&[u8]] = &[
        include_bytes!("../assets/fonts/Inter-Regular.ttf"),
        include_bytes!("../assets/fonts/Inter-Italic.ttf"),
        include_bytes!("../assets/fonts/Inter-Medium.ttf"),
        include_bytes!("../assets/fonts/Inter-SemiBold.ttf"),
        include_bytes!("../assets/fonts/Inter-Bold.ttf"),
        include_bytes!("../assets/fonts/Inter-BoldItalic.ttf"),
    ];
    let mono: &[&[u8]] = &[
        include_bytes!("../assets/fonts/JetBrainsMono-Regular.ttf"),
        include_bytes!("../assets/fonts/JetBrainsMono-Italic.ttf"),
        include_bytes!("../assets/fonts/JetBrainsMono-Medium.ttf"),
        include_bytes!("../assets/fonts/JetBrainsMono-SemiBold.ttf"),
        include_bytes!("../assets/fonts/JetBrainsMono-Bold.ttf"),
        include_bytes!("../assets/fonts/JetBrainsMono-BoldItalic.ttf"),
    ];
    ui.iter().chain(mono).copied().map(Cow::Borrowed).collect()
}

/// Bundled themes by the name `--theme` takes.
pub const THEMES: &[(&str, &str)] = &[
    ("dark", include_str!("../assets/themes/dark.json")),
    (
        "dark_purple",
        include_str!("../assets/themes/dark_purple.json"),
    ),
    ("light", include_str!("../assets/themes/light.json")),
];

pub const DEFAULT_KEYMAP: &str = include_str!("../assets/keymap/default.json");

/// WEEP's own actions' chords in a keymap preset (Fleet's file names them
/// not): the IDE's defaults, in Fleet's keymap format, each bound only where
/// the preset leaves it free (`weep_keymap::Keymap::merge_preset`).
pub fn preset_extras(preset: &str) -> Option<&'static str> {
    match preset {
        "intellij" => Some(include_str!("../assets/keymap/intellij-weep.json")),
        _ => None,
    }
}

/// An icon by its path under `assets/icons`, `size` pixels square, painted in
/// `color`; one of `COLOUR_ICONS` is drawn in its own colours instead, from
/// its dark variant under a dark theme.
pub fn icon(path: &str, size: f32, color: Hsla) -> Icon {
    match COLOUR_ICONS.iter().find(|c| c.path == path) {
        Some(colour) => Icon::Colour(img(colour.source(size)).size(px(size)).flex_shrink_0()),
        None => Icon::Mask(
            svg()
                .path(SharedString::from(format!("icons/{path}.svg")))
                .size(px(size))
                .flex_shrink_0()
                .text_color(color),
        ),
    }
}

/// What `icon` makes: a mask in one colour, or an image in the icon's own.
/// Styled and interactive as either is, so a caller sizes, places and
/// hovers it without knowing which.
pub enum Icon {
    Mask(Svg),
    Colour(gpui::Img),
}

impl Styled for Icon {
    fn style(&mut self) -> &mut StyleRefinement {
        match self {
            Icon::Mask(s) => s.style(),
            Icon::Colour(i) => i.style(),
        }
    }
}

impl InteractiveElement for Icon {
    fn interactivity(&mut self) -> &mut Interactivity {
        match self {
            Icon::Mask(s) => s.interactivity(),
            Icon::Colour(i) => i.interactivity(),
        }
    }
}

impl IntoElement for Icon {
    type Element = AnyElement;

    fn into_element(self) -> AnyElement {
        match self {
            Icon::Mask(s) => s.into_any_element(),
            Icon::Colour(i) => i.into_any_element(),
        }
    }
}

/// A file-type icon drawn in its own colours, as Fleet's are: the expui
/// set's light file, and `<name>_dark` for a dark theme where the set has one.
pub struct ColourIcon {
    pub path: &'static str,
    pub dark: bool,
}

const fn colour(path: &'static str, dark: bool) -> ColourIcon {
    ColourIcon { path, dark }
}

/// Every icon `icon` draws in colour. The rest (Rust's gear, the text
/// file's lines, WEEP's own outlines) are one shape in one fill and stay
/// masks in the caller's colour, as Fleet's grey gear and lines do.
pub static COLOUR_ICONS: &[ColourIcon] = &[
    colour("expui/status/info", false),
    colour("expui/status/warning", false),
    colour("expui/status/error", false),
    colour("expui/status/success", false),
    colour("expui/fileTypes/toml", true),
    colour("expui/fileTypes/json", true),
    colour("expui/fileTypes/markdown", true),
    colour("expui/fileTypes/yaml", true),
    colour("expui/fileTypes/html", true),
    colour("expui/fileTypes/css", false),
    colour("expui/fileTypes/javaScript", true),
    colour("expui/fileTypes/typeScript", true),
    colour("expui/fileTypes/shell", true),
    colour("expui/fileTypes/archive", true),
    colour("expui/fileTypes/image", true),
    colour("expui/fileTypes/xml", true),
    colour("expui/fileTypes/gitignore", false),
    colour("expui/fileTypes/properties", true),
    colour("expui/fileTypes/csv", true),
    colour("expui/fileTypes/sql", true),
    colour("expui/fileTypes/font", true),
    colour("expui/fileTypes/docker", true),
    colour("expui/fileTypes/c", true),
    colour("expui/fileTypes/cpp", true),
    colour("expui/fileTypes/h", true),
    colour("expui/fileTypes/editorConfig", true),
    colour("expui/fileTypes/vue", false),
    colour("expui/python/python", true),
    colour("expui/general/inspections/inspectionsTypos", true),
    colour("expui/general/inspections/inspectionsGrammar", true),
    colour("expui/grazie/styleSuggestion", true),
];

impl ColourIcon {
    /// The bundled file for a light or a dark theme.
    fn file(&self, dark: bool) -> String {
        if dark && self.dark {
            format!("icons/{}_dark.svg", self.path)
        } else {
            format!("icons/{}.svg", self.path)
        }
    }

    /// The image source: the icon drawn at the device pixels it shows on, in
    /// the current theme's variant, once a size (the toolbar logo's way, so
    /// it is sharp at any zoom and scale).
    fn source(&'static self, size: f32) -> ImageSource {
        ImageSource::Custom(Arc::new(move |window: &mut Window, cx: &mut App| {
            let dark = cx
                .try_global::<crate::theme::Theme>()
                .is_none_or(|t| t.dark);
            let pixels = icon_pixels(size, window.scale_factor());
            colour_image(self, dark, pixels, cx).map(Ok)
        }))
    }
}

/// The side of an icon's bitmap in device pixels.
fn icon_pixels(size: f32, scale: f32) -> u32 {
    (size * scale).round().max(1.) as u32
}

/// The coloured icons drawn so far, by file and side in device pixels.
#[derive(Default)]
struct ColourImages(std::collections::HashMap<(&'static str, bool, u32), Arc<RenderImage>>);

impl gpui::Global for ColourImages {}

fn colour_image(
    icon: &'static ColourIcon,
    dark: bool,
    pixels: u32,
    cx: &mut App,
) -> Option<Arc<RenderImage>> {
    let dark = dark && icon.dark;
    let key = (icon.path, dark, pixels);
    if let Some(image) = cx.try_global::<ColourImages>().and_then(|c| c.0.get(&key)) {
        return Some(image.clone());
    }
    let bytes = cx.asset_source().load(&icon.file(dark)).ok()??;
    let renderer = cx.svg_renderer();
    let side = gpui::DevicePixels(pixels as i32);
    let image = renderer
        .render_parsed(
            &renderer.parse_svg(&bytes).ok()?,
            gpui::SvgSize::ExactSize(gpui::size(side, side)),
        )
        .ok()?;
    cx.default_global::<ColourImages>()
        .0
        .insert(key, image.clone());
    Some(image)
}

/// A `.txt` file's icon (the scratch files' too), as Fleet's.
pub const TEXT_FILE_ICON: &str = "expui/fileTypes/text";

/// The icon a file row and a tab show for `name`, by its language in the
/// language table (`weep_lang`), else by its extension or name. Fleet's
/// file-type icons are coloured drawings; WEEP's are the expui set's
/// (Apache 2.0), drawn in colour (`COLOUR_ICONS`), where the set has the
/// type. Where it has not (React, Svelte, Astro, anything unknown), WEEP's
/// own outlines, one colour.
pub fn file_icon(name: &str) -> &'static str {
    let ext = extension(name);
    match file_language(name) {
        Some("rust") => "expui/language/rust",
        Some("toml") => "expui/fileTypes/toml",
        Some("json" | "jsonc") => "expui/fileTypes/json",
        Some("markdown") => "expui/fileTypes/markdown",
        Some("javascript") => "expui/fileTypes/javaScript",
        Some("typescript") => "expui/fileTypes/typeScript",
        // Fleet shows the React atom for both.
        Some("javascriptreact" | "typescriptreact") => "weep/file-react",
        Some("html") => "expui/fileTypes/html",
        Some("css" | "scss" | "less") => "expui/fileTypes/css",
        Some("vue") => "expui/fileTypes/vue",
        Some("svelte") => "weep/file-svelte",
        Some("astro") => "weep/file-astro",
        // A header has the set's own "H" (C's and C++'s alike).
        Some("c" | "cpp") if matches!(ext.as_str(), "h" | "hh" | "hpp" | "hxx" | "h++") => {
            "expui/fileTypes/h"
        }
        Some("c") => "expui/fileTypes/c",
        Some("cpp") => "expui/fileTypes/cpp",
        Some("python") => "expui/python/python",
        // The C# and F# pack: WEEP's own outlines with a sharp, and an @ for
        // Razor (the expui set has none of the three).
        Some("csharp") => "weep/file-csharp",
        Some("fsharp") => "weep/file-fsharp",
        Some("razor") => "weep/file-razor",
        // The Go pack: WEEP's own outline for a Go file; the module files
        // the text icon, as Fleet shows them.
        Some("go") => "weep/file-go",
        Some("go.mod" | "go.work" | "go.sum") => TEXT_FILE_ICON,
        // The Java and Kotlin pack: WEEP's own outlines; a Kotlin script
        // Kotlin's, a properties file the expui set's.
        Some("java") => "weep/file-java",
        Some("kotlin" | "kotlinscript") => "weep/file-kotlin",
        Some("groovy") => "weep/file-groovy",
        Some("java-properties") => "expui/fileTypes/properties",
        // The HTTP client's request files: WEEP's own outline.
        Some("http") => "weep/file-http",
        // YAML under every name its row claims (`.clang-format`).
        Some("yaml") => "expui/fileTypes/yaml",
        // jig's command files: WEEP's own outline.
        Some("jig") => "weep/file-jig",
        // Docker: the expui set's, a Compose file's too (`docs/docker.md`).
        Some("dockerfile" | "dockercompose") => "expui/fileTypes/docker",
        // The shells' scripts, their start files (`.bashrc`) too.
        Some("shellscript" | "zsh" | "fish" | "powershell") => "expui/fileTypes/shell",
        Some("sql") => "expui/fileTypes/sql",
        Some("csv" | "tsv") => "expui/fileTypes/csv",
        _ => match ext.as_str() {
            "json5" => "expui/fileTypes/json",
            // A plain text file, the scratch files New File makes among
            // them: Fleet's text icon is the expui set's four lines.
            "txt" => TEXT_FILE_ICON,
            "yaml" | "yml" => "expui/fileTypes/yaml",
            "xml" | "xsd" | "xsl" | "xslt" | "plist" => "expui/fileTypes/xml",
            "sh" | "bash" | "zsh" | "fish" | "ksh" => "expui/fileTypes/shell",
            "properties" => "expui/fileTypes/properties",
            "png" | "jpg" | "jpeg" | "gif" | "bmp" | "ico" | "webp" | "svg" | "tif" | "tiff" => {
                "expui/fileTypes/image"
            }
            "zip" | "jar" | "tar" | "gz" | "tgz" | "bz2" | "xz" | "zst" | "7z" | "rar" => {
                "expui/fileTypes/archive"
            }
            "ttf" | "otf" | "woff" | "woff2" => "expui/fileTypes/font",
            _ => match name.to_ascii_lowercase().as_str() {
                "dockerfile" | "containerfile" => "expui/fileTypes/docker",
                ".gitignore" | ".gitattributes" | ".gitmodules" => "expui/fileTypes/gitignore",
                ".editorconfig" => "expui/fileTypes/editorConfig",
                _ if name.ends_with(".dockerfile") => "expui/fileTypes/docker",
                _ => "weep/file-text",
            },
        },
    }
}

/// The language-table id of the file `name`, if the table has its language.
pub fn file_language(name: &str) -> Option<&'static str> {
    weep_lang::of_path(std::path::Path::new(name)).map(|l| l.id)
}

/// `name`'s extension, lower-cased (empty without one).
pub fn extension(name: &str) -> String {
    name.rsplit_once('.')
        .map(|(_, e)| e.to_ascii_lowercase())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(target_os = "windows")]
    #[test]
    fn directwrite_resolves_the_bundled_ui_weights() {
        use gpui::{FontStyle, FontWeight};

        let platform = gpui_platform::current_platform(false);
        let text = platform.text_system();
        text.add_fonts(fonts()).unwrap();
        for style in [FontStyle::Normal, FontStyle::Italic] {
            let advance = |weight| {
                let mut font = gpui::font(UI_FONT);
                font.style = style;
                font.weight = weight;
                let id = text.font_id(&font).unwrap();
                let glyph = text.glyph_for_char(id, 'a').unwrap();
                assert!(text.glyph_for_char(id, 'Я').is_some());
                text.advance(id, glyph).unwrap().width
            };
            let medium = advance(FontWeight::MEDIUM);
            assert!(advance(FontWeight::NORMAL) < medium);
            assert!(medium < advance(FontWeight::SEMIBOLD));
        }
    }

    #[test]
    fn file_icons_follow_the_language_table() {
        for (name, icon) in [
            ("main.rs", "expui/language/rust"),
            ("Cargo.toml", "expui/fileTypes/toml"),
            ("a.json", "expui/fileTypes/json"),
            ("a.JSONC", "expui/fileTypes/json"),
            ("a.json5", "expui/fileTypes/json"),
            ("README.md", "expui/fileTypes/markdown"),
            ("app.js", "expui/fileTypes/javaScript"),
            ("app.mjs", "expui/fileTypes/javaScript"),
            ("app.cjs", "expui/fileTypes/javaScript"),
            ("shape.ts", "expui/fileTypes/typeScript"),
            ("shape.mts", "expui/fileTypes/typeScript"),
            ("shape.d.ts", "expui/fileTypes/typeScript"),
            ("view.jsx", "weep/file-react"),
            ("view.TSX", "weep/file-react"),
            ("index.html", "expui/fileTypes/html"),
            ("a.HTM", "expui/fileTypes/html"),
            ("style.css", "expui/fileTypes/css"),
            ("style.scss", "expui/fileTypes/css"),
            ("style.less", "expui/fileTypes/css"),
            ("tsconfig.json", "expui/fileTypes/json"),
            ("App.vue", "expui/fileTypes/vue"),
            ("+page.svelte", "weep/file-svelte"),
            ("index.astro", "weep/file-astro"),
            ("list.c", "expui/fileTypes/c"),
            ("list.h", "expui/fileTypes/h"),
            ("shapes.cpp", "expui/fileTypes/cpp"),
            ("shapes.hpp", "expui/fileTypes/h"),
            ("main.py", "expui/python/python"),
            ("stubs.PYI", "expui/python/python"),
            ("gui.pyw", "expui/python/python"),
            ("query.sql", "expui/fileTypes/sql"),
            ("table.csv", "expui/fileTypes/csv"),
            ("conf.yaml", "expui/fileTypes/yaml"),
            ("ci.YML", "expui/fileTypes/yaml"),
            ("pom.xml", "expui/fileTypes/xml"),
            ("run.sh", "expui/fileTypes/shell"),
            ("app.properties", "expui/fileTypes/properties"),
            ("logo.png", "expui/fileTypes/image"),
            ("logo.svg", "expui/fileTypes/image"),
            ("archive.zip", "expui/fileTypes/archive"),
            ("font.ttf", "expui/fileTypes/font"),
            ("Dockerfile", "expui/fileTypes/docker"),
            ("app.dockerfile", "expui/fileTypes/docker"),
            ("Dockerfile.dev", "expui/fileTypes/docker"),
            ("compose.yaml", "expui/fileTypes/docker"),
            ("docker-compose.test.yml", "expui/fileTypes/docker"),
            ("other.yaml", "expui/fileTypes/yaml"),
            (".gitignore", "expui/fileTypes/gitignore"),
            (".editorconfig", "expui/fileTypes/editorConfig"),
            ("Program.cs", "weep/file-csharp"),
            ("build.CSX", "weep/file-csharp"),
            ("Shapes.fs", "weep/file-fsharp"),
            ("Shapes.fsi", "weep/file-fsharp"),
            ("script.fsx", "weep/file-fsharp"),
            ("App.csproj", "weep/file-text"),
            ("Index.razor", "weep/file-razor"),
            ("Home.cshtml", "weep/file-razor"),
            ("main.go", "weep/file-go"),
            ("users.http", "weep/file-http"),
            ("api.REST", "weep/file-http"),
            ("jigfile", "weep/file-jig"),
            (".jigfile", "weep/file-jig"),
            ("db.jig", "weep/file-jig"),
            ("http-client.env.json", "expui/fileTypes/json"),
            ("go.mod", "expui/fileTypes/text"),
            ("go.work", "expui/fileTypes/text"),
            ("go.sum", "expui/fileTypes/text"),
            ("Shapes.java", "weep/file-java"),
            ("Shapes.kt", "weep/file-kotlin"),
            ("build.gradle.kts", "weep/file-kotlin"),
            ("build.gradle", "weep/file-groovy"),
            ("Jenkinsfile", "weep/file-groovy"),
            ("gradle.properties", "expui/fileTypes/properties"),
            ("pom.xml", "expui/fileTypes/xml"),
            ("notes.txt", "expui/fileTypes/text"),
            ("scratch_1.TXT", "expui/fileTypes/text"),
            ("Makefile", "weep/file-text"),
            ("schema.graphql", "weep/file-text"),
        ] {
            assert_eq!(file_icon(name), icon, "{name}");
            // Every icon named is bundled.
            let path = format!("icons/{icon}.svg");
            assert!(FILES.iter().any(|(p, _)| *p == path), "{path}");
        }
    }

    #[test]
    fn colour_icons_are_bundled_in_both_variants() {
        for icon in COLOUR_ICONS {
            for dark in [false, true] {
                let file = icon.file(dark);
                assert!(FILES.iter().any(|(p, _)| *p == file), "{file}");
            }
            // A dark variant is bundled exactly when the table says the set has one.
            let dark = format!("icons/{}_dark.svg", icon.path);
            assert_eq!(FILES.iter().any(|(p, _)| *p == dark), icon.dark, "{dark}");
        }
        let js = COLOUR_ICONS
            .iter()
            .find(|c| c.path == "expui/fileTypes/javaScript")
            .unwrap();
        assert_eq!(js.file(false), "icons/expui/fileTypes/javaScript.svg");
        assert_eq!(js.file(true), "icons/expui/fileTypes/javaScript_dark.svg");
        // Rust's gear and the text lines are masks, as Fleet's grey ones.
        for mask in ["expui/language/rust", TEXT_FILE_ICON, "weep/file-react"] {
            assert!(COLOUR_ICONS.iter().all(|c| c.path != mask), "{mask}");
        }
    }

    #[test]
    fn status_symbols_keep_the_white_glyph_over_their_fill() {
        for name in ["info", "warning", "error", "success"] {
            let path = format!("expui/status/{name}");
            assert!(
                matches!(icon(&path, 16., gpui::black()), Icon::Colour(_)),
                "{path}"
            );
        }
    }

    #[test]
    fn colour_icons_are_drawn_at_device_pixels() {
        assert_eq!(icon_pixels(16., 1.), 16);
        assert_eq!(icon_pixels(16., 2.), 32);
        assert_eq!(icon_pixels(16. * 1.1, 1.5), 26);
        assert_eq!(icon_pixels(0., 2.), 1);
    }
}
