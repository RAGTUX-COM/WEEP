//! What Fleet's Settings tool shows, page by page: the sections and groups
//! of its left tree, each row's label, the `settings.json` key it writes,
//! the kind of control and Fleet's default as the page displayed it. Read
//! off its pages on 2026-11-02 (batch 8, `docs/fleet-probe.md` seventh pass)
//! and again in Fleet 1.48.261 on Linux, each control changed and the file
//! Fleet wrote read back: that pass named the keys the first did not know
//! (inlay hints, the two scrollbar rows, the terminal's shell integration
//! and toolchain rows), the dropdowns' values and order, and which rows grey
//! out while another is off.
//!
//! In each group Fleet's rows come first, in Fleet's order, then WEEP's own:
//! its `weep.*` keys and the Fleet keys that have no row on Fleet's page
//! (`editor.showBreakpoints`, `smoothScrolling`, `scrollSensitivity`,
//! `git.enable3WayDiffView`). Groups of WEEP's alone (Spelling, Smart Mode,
//! TODO) come after Fleet's in their section.
//!
//! Left out: Editor > Code's two AI rows ("Enable AI code completion",
//! "Enable syntax highlighting in AI code completion": WEEP has no AI
//! completion), Application > Collaboration (WEEP has no collaboration), the
//! Account section (no JetBrains account), and in the workspace scope
//! General's "Exclude folders from workspace" (`excluded`, which WEEP does
//! not read) and Run and Debug's "Reload classes after compilation" (the
//! JVM's).

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    /// A list of (JSON value, label) pairs.
    Dropdown(&'static [(&'static str, &'static str)]),
    Text,
    Number,
    Checkbox,
    /// "Edit in settings.json": the value has no control.
    Link,
    /// M10: a toolchain kind's choice (the workspace scope's Toolchains
    /// section): a dropdown showing the toolchain in use, which opens the
    /// "Toolchains" selector. Shown only while a file of the kind is in the
    /// workspace, as Fleet shows its Node.js row.
    Toolchain(&'static str),
    /// A dropdown of the machine's font families (Fleet lists every family
    /// installed, in the system's order, and writes the family's name). With
    /// `same_as_editor`, "Same as in the editor" comes first and is written
    /// as that string (Fleet's `terminal.fontFamily` default).
    Font {
        same_as_editor: bool,
    },
    /// The terminal's default profile: a dropdown of the shells found
    /// (`weep-terminal`'s profiles), Fleet's "system" for the system's shell,
    /// a separator and "Edit Terminal Profiles..." (inserting
    /// `"terminal.profiles": []` into settings.json).
    TerminalProfile,
}

/// When a row is enabled: Fleet greys a row out, keeping its value, while
/// another key's value says it does not apply (Tooltip delay while the hover
/// tooltip is off, Auto-fetch interval while auto-fetch is off, a
/// formatter's glob while its mode is Never).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Enable {
    /// The key the row depends on.
    pub key: &'static str,
    /// A JSON literal compared with that key's value (its default when unset).
    pub value: &'static str,
    /// Enabled while the value equals `value` (true), or while it differs (false).
    pub equal: bool,
}

#[derive(Clone, Copy, Debug)]
pub struct Item {
    pub label: &'static str,
    pub key: &'static str,
    pub kind: Kind,
    /// Fleet's default, as a JSON literal.
    pub default: &'static str,
    /// The secondary line under a checkbox.
    pub description: Option<&'static str>,
    /// Drawn a step in (Fleet indents "Tooltip delay" under its checkbox).
    pub indent: bool,
    /// When the row is enabled; None for always.
    pub enabled: Option<Enable>,
    /// A sub-heading drawn above the row inside its group (On reformat's
    /// "ESLint" and "StyleLint"); Fleet puts the row's modified mark on it.
    pub heading: Option<&'static str>,
    /// A drop-down row whose label Fleet centres on the control: most
    /// raise it 3 (`SETTINGS_LABEL_RAISE`), its enum rows below do not.
    /// No rule in what the page shows tells the two apart.
    pub centred: bool,
}

#[derive(Clone, Copy, Debug)]
pub struct Group {
    /// None for a section with a single, untitled group (General).
    pub title: Option<&'static str>,
    pub items: &'static [Item],
}

#[derive(Clone, Copy, Debug)]
pub struct Section {
    pub title: &'static str,
    pub groups: &'static [Group],
}

pub(crate) const fn item(
    label: &'static str,
    key: &'static str,
    kind: Kind,
    default: &'static str,
) -> Item {
    Item {
        label,
        key,
        kind,
        default,
        description: None,
        indent: false,
        enabled: None,
        heading: None,
        centred: false,
    }
}

const fn described(
    label: &'static str,
    key: &'static str,
    default: &'static str,
    description: &'static str,
) -> Item {
    check(label, key, default).describe(description)
}

const fn check(label: &'static str, key: &'static str, default: &'static str) -> Item {
    item(label, key, Kind::Checkbox, default)
}

const fn link(label: &'static str, key: &'static str) -> Item {
    item(label, key, Kind::Link, "null")
}

impl Item {
    /// With the secondary line under the row.
    const fn describe(mut self, description: &'static str) -> Item {
        self.description = Some(description);
        self
    }

    /// Drawn a step in, under the row it depends on.
    const fn indented(mut self) -> Item {
        self.indent = true;
        self
    }

    /// Enabled only while `key`'s value is `value` (a JSON literal).
    const fn enabled_if(mut self, key: &'static str, value: &'static str) -> Item {
        self.enabled = Some(Enable {
            key,
            value,
            equal: true,
        });
        self
    }

    /// Enabled only while `key`'s value is not `value` (a JSON literal).
    const fn enabled_unless(mut self, key: &'static str, value: &'static str) -> Item {
        self.enabled = Some(Enable {
            key,
            value,
            equal: false,
        });
        self
    }

    /// With a sub-heading above it.
    const fn under(mut self, heading: &'static str) -> Item {
        self.heading = Some(heading);
        self
    }

    /// A drop-down whose label is centred on the control, as Fleet's
    /// Theme, Show whitespace, Line numbers, Indent using and Caret shape.
    const fn centred(mut self) -> Item {
        self.centred = true;
        self
    }
}

/// `editor.guides`' link row: its default `[]` as Fleet's reset tooltip
/// names it ("Reset to default: []", Linux probe 2026-12-09).
const fn guides() -> Item {
    item("Visual guides position", "editor.guides", Kind::Link, "[]")
}

const SKINS: &[(&str, &str)] = &[("\"fleet\"", "Fleet"), ("\"tui\"", "Terminal (TUI)")];
// WEEP's own (`weep.editor.highlightStyle`).
const HIGHLIGHT_STYLES: &[(&str, &str)] = &[("\"vscode\"", "VS Code"), ("\"fleet\"", "Fleet")];
// WEEP's own (`weep.editor.softWrapMarks`).
const SOFT_WRAP_MARKS: &[(&str, &str)] = &[
    ("\"caretLine\"", "On the caret's line only"),
    ("\"all\"", "On every wrapped line"),
    ("\"off\"", "Off"),
];
// WEEP's own (`weep.scrollbar.thumb`).
const SCROLLBAR_THUMBS: &[(&str, &str)] = &[
    ("\"wide\"", "Wide"),
    ("\"fleet\"", "Fleet"),
    ("\"vscode\"", "VS Code"),
];
// WEEP's own (`weep.editor.currentLineHighlight`).
const CURRENT_LINE_HIGHLIGHTS: &[(&str, &str)] = &[
    ("\"row\"", "The caret's row"),
    ("\"line\"", "The whole wrapped line"),
];
// WEEP's own (`weep.html.obsoleteAttributes`).
const OBSOLETE_ATTRIBUTES: &[(&str, &str)] = &[
    ("\"warning\"", "Warning"),
    ("\"weakWarning\"", "Weak warning"),
    ("\"off\"", "Off"),
];
// WEEP's own (`weep.keymap.style`).
const KEYMAP_STYLES: &[(&str, &str)] = &[("\"table\"", "Table"), ("\"fleet\"", "Fleet")];
// The databases pack's step 14, WEEP's own (`weep.database.mcp.permissions.*`):
// what an agent's call through the MCP server may do.
const AGENT_PERMISSIONS: &[(&str, &str)] = &[
    ("\"ask\"", "Ask every time"),
    ("\"allow\"", "Allow"),
    ("\"deny\"", "Deny"),
];
// M9, WEEP's own (`weep.tests.runner`).
const TEST_RUNNERS: &[(&str, &str)] = &[
    ("\"cargo\"", "cargo test"),
    ("\"nextest\"", "cargo nextest"),
];
// The "On reformat" modes as Fleet's page lists them and the values it
// writes (the 1.48.261 probe). Prettier's "Never" is plain; ESLint's and
// StyleLint's say what runs instead.
const PRETTIER_MODES: &[(&str, &str)] = &[
    ("\"Auto\"", "If detected (run if found in the project)"),
    ("\"Disabled\"", "Never"),
    ("\"Enabled\"", "Always"),
];
const LINTER_MODES: &[(&str, &str)] = &[
    ("\"Auto\"", "If detected (run if found in the project)"),
    ("\"Disabled\"", "Never (run only fleet formatter)"),
    ("\"Enabled\"", "Always"),
];
// The words under each mode and each glob. Fleet links "Code – Reformat on
// save" and "glob pattern"; WEEP shows them as text.
const ON_SAVE: &str = "To run on save, enable Code – Reformat on save";
const GLOB: &str = "Use a glob pattern, for example: {**/*,*}.{js,ts,jsx,tsx}";
const GO_PARAMS: &str = "gopls organizes the imports; of goimports' arguments it takes -local";
const CS_GLOB: &str = "Use a glob pattern, for example: {**/*,*}.cs";
/// Fleet's dropdown order. "Sync with OS" follows the system's light or
/// dark appearance (`settings.rs`).
const THEMES: &[(&str, &str)] = &[
    ("\"dark_purple\"", "Dark Purple"),
    ("\"dark\"", "Fleet Dark"),
    ("\"light\"", "Fleet Light"),
    ("\"sync-with-os\"", "Sync with OS"),
];
/// Fleet's ten steps, then WEEP's own 2.5 and 3.0, past Fleet's 2.0 up to
/// WEEP's `weep_settings::ZOOM_MAX`.
pub(crate) const ZOOMS: &[(&str, &str)] = &[
    ("0.7", "70%"),
    ("0.8", "80%"),
    ("0.9", "90%"),
    ("1.0", "100%"),
    ("1.1", "110%"),
    ("1.2", "120%"),
    ("1.3", "130%"),
    ("1.5", "150%"),
    ("1.7", "170%"),
    ("2.0", "200%"),
    // WEEP's own.
    ("2.5", "250%"),
    ("3.0", "300%"),
];
/// Fleet's list on Linux, in its order.
#[cfg(target_os = "linux")]
const KEYMAPS: &[(&str, &str)] = &[
    ("\"fleet\"", "Fleet"),
    ("\"intellij\"", "IntelliJ IDEA"),
    ("\"vscode\"", "VS Code"),
    ("\"emacs\"", "Emacs"),
    ("\"eclipse\"", "Eclipse"),
    ("\"sublimeText\"", "Sublime Text"),
];
/// Off Linux, Linux's list with IntelliJ IDEA Classic and Visual Studio,
/// which Fleet does not list on Linux: an estimate, Fleet's list there was
/// not read.
#[cfg(not(target_os = "linux"))]
const KEYMAPS: &[(&str, &str)] = &[
    ("\"fleet\"", "Fleet"),
    ("\"intellij\"", "IntelliJ IDEA"),
    ("\"ij-classic\"", "IntelliJ IDEA Classic"),
    ("\"visual-studio\"", "Visual Studio"),
    ("\"vscode\"", "VS Code"),
    ("\"emacs\"", "Emacs"),
    ("\"eclipse\"", "Eclipse"),
    ("\"sublimeText\"", "Sublime Text"),
];
const AUTO_SAVE: &[(&str, &str)] = &[
    ("\"Off\"", "Off"),
    ("\"OnFocus\"", "On focus change"),
    ("\"AfterDelay\"", "After delay"),
];
const WHITESPACE: &[(&str, &str)] = &[("\"All\"", "All"), ("\"None\"", "None")];
const LINE_NUMBERS: &[(&str, &str)] = &[
    ("\"Off\"", "Off"),
    ("\"On\"", "On"),
    ("\"Relative\"", "Relative"),
];
const INDENT: &[(&str, &str)] = &[("\"Spaces\"", "Spaces"), ("\"Tabs\"", "Tabs")];
// Fleet's values as its Settings dropdown writes and labels them; WEEP
// draws all five.
const CARETS: &[(&str, &str)] = &[
    ("\"Block\"", "Block"),
    ("\"Outline\"", "Outline"),
    ("\"Underline\"", "Underline"),
    ("\"Vertical\"", "Vertical"),
    ("\"VerticalThin\"", "VerticalThin"),
];
const CLICKS: &[(&str, &str)] = &[
    ("\"singleClick\"", "Single click"),
    ("\"doubleClick\"", "Double click"),
];
// Each written as its label; "Same as in the editor" follows
// `editor.caretShape` (`weep_settings::Settings::terminal_caret_shape`).
// WEEP's own (`weep.terminal.confirmClose`, M13).
const CONFIRM_CLOSE: &[(&str, &str)] = &[
    ("\"automatic\"", "While something runs in it"),
    ("\"always\"", "Always"),
    ("\"never\"", "Never"),
];
const TERMINAL_CARETS: &[(&str, &str)] = &[
    ("\"Block\"", "Block"),
    ("\"Outline\"", "Outline"),
    ("\"Same as in the editor\"", "Same as in the editor"),
    ("\"Underline\"", "Underline"),
    ("\"Vertical\"", "Vertical"),
    ("\"VerticalThin\"", "VerticalThin"),
];
/// `terminal.profile.default`: Fleet's "system", the system's shell
/// (`weep_terminal::Profile::default_of`); Windows' page showed `pwsh`.
#[cfg(not(windows))]
const DEFAULT_PROFILE: &str = "\"system\"";
#[cfg(windows)]
const DEFAULT_PROFILE: &str = "\"pwsh\"";

/// The web pack's step 2: Fleet's "On reformat" group (Tools), in the
/// workspace scope only, as Fleet shows it. Its keys from
/// `documentation.yaml`, its labels, values, descriptions and sub-headings
/// as Fleet 1.48.261's page shows them, but two of the owner's decisions:
/// Prettier's mode defaults to WEEP's `Auto` where Fleet's page shows
/// "Never" (decision 5), and the globs take Vue, Svelte and Astro files too.
/// Shown only while the workspace holds a file a row's glob takes
/// (`settings_view`, [`formatting_key`]): WEEP's rule, where Fleet always
/// shows it.
const ON_REFORMAT: Group = Group {
    title: Some("On reformat"),
    items: &[
        item(
            "Run Prettier",
            "prettier.mode",
            Kind::Dropdown(PRETTIER_MODES),
            "\"Auto\"",
        )
        .describe(ON_SAVE),
        item(
            "Run for files",
            "prettier.applicableFilesGlob",
            Kind::Text,
            "\"{**/*,*}.{js,ts,jsx,tsx,vue,svelte,astro}\"",
        )
        .describe(GLOB)
        .enabled_unless("prettier.mode", "\"Disabled\""),
        item(
            "Path to Prettier binary",
            "prettier.specificBinary",
            Kind::Text,
            "\"\"",
        )
        .enabled_if("prettier.mode", "\"Enabled\""),
        item(
            "Run ESLint",
            "nodejs.editor.formatOnSave.eslint.mode",
            Kind::Dropdown(LINTER_MODES),
            "\"Auto\"",
        )
        .describe(ON_SAVE)
        .under("ESLint"),
        item(
            "Run for files",
            "nodejs.editor.formatOnSave.eslint.glob",
            Kind::Text,
            "\"{**/*,*}.{js,ts,jsx,tsx,vue,svelte,astro}\"",
        )
        .describe(GLOB)
        .enabled_unless("nodejs.editor.formatOnSave.eslint.mode", "\"Disabled\""),
        item(
            "Run StyleLint",
            "nodejs.editor.formatOnSave.stylelint.mode",
            Kind::Dropdown(LINTER_MODES),
            "\"Auto\"",
        )
        .describe(ON_SAVE)
        .under("StyleLint"),
        item(
            "Run for files",
            "nodejs.editor.formatOnSave.stylelint.glob",
            Kind::Text,
            "\"{**/*,*}.{css, less, scss}\"",
        )
        .describe(GLOB)
        .enabled_unless("nodejs.editor.formatOnSave.stylelint.mode", "\"Disabled\""),
        // The C# and F# pack's rung 1 (decision 5): CSharpier, on WEEP's own
        // keys named as Prettier's (Fleet has none), shown where a C# file is.
        item(
            "Run CSharpier",
            "weep.csharpier.mode",
            Kind::Dropdown(PRETTIER_MODES),
            "\"Auto\"",
        )
        .describe(ON_SAVE)
        .under("CSharpier"),
        item(
            "Run for files",
            "weep.csharpier.applicableFilesGlob",
            Kind::Text,
            "\"{**/*,*}.cs\"",
        )
        .describe(CS_GLOB)
        .enabled_unless("weep.csharpier.mode", "\"Disabled\""),
        item(
            "Path to CSharpier binary",
            "weep.csharpier.specificBinary",
            Kind::Text,
            "\"\"",
        )
        .enabled_if("weep.csharpier.mode", "\"Enabled\""),
        // The Go pack: Fleet's `go.imports` and `go.imports.params`, a row
        // whose mode is a boolean key (a checkbox), shown where a Go file
        // is. The labels are WEEP's (Fleet's page was not seen with its Go
        // plugin's rows); the default off is an estimate (`docs/go.md`).
        check("Organize imports", "go.imports", "false")
            .describe(ON_SAVE)
            .under("Go"),
        item(
            "goimports arguments",
            "go.imports.params",
            Kind::Text,
            "\"\"",
        )
        .describe(GO_PARAMS)
        .enabled_if("go.imports", "true"),
    ],
};

/// Whether `key` is one of the "On reformat" rows' (a formatter row's key
/// in `weep_lang::formatters`), which show only where a tool may run.
#[cfg(test)]
pub fn formatting_key(key: &str) -> bool {
    formatting_row(key).is_some()
}

/// The formatter row whose "On reformat" row `key` is: its rows show only
/// where that tool may run (CSharpier's where a C# file is, Prettier's
/// where a web file is).
pub fn formatting_row(key: &str) -> Option<&'static str> {
    weep_lang::formatters::FORMATTERS
        .iter()
        .find(|row| {
            let has = |k: Option<&str>| k == Some(key);
            row.mode_key == key || has(row.glob_key) || has(row.binary_key) || has(row.params_key)
        })
        .map(|row| row.id)
}

pub const SECTIONS: &[Section] = &[
    Section {
        title: "General",
        groups: &[Group {
            title: None,
            items: &[
                item("Theme", "theme", Kind::Dropdown(THEMES), "\"dark\"").centred(),
                item("Zoom", "zoomLevel", Kind::Dropdown(ZOOMS), "1.0"),
                item("Keymap", "keymap", Kind::Dropdown(KEYMAPS), "\"fleet\""),
                item("Auto save", "autoSave", Kind::Dropdown(AUTO_SAVE), "\"OnFocus\""),
                // Fleet's row as its General page shows it (the vim probe,
                // `21-settings-vim.png`); Fleet links "limited features".
                described(
                    "Enable Vim emulation",
                    "vimEmulationEnabled",
                    "false",
                    "Experimental version with limited features",
                ),
                // WEEP's own row: Fleet has no skin (`weep.skin`).
                item("Skin", "weep.skin", Kind::Dropdown(SKINS), "\"fleet\""),
                // WEEP's own row: the Keymap tab as VS Code's table or Fleet's list.
                item(
                    "Keymap tab style",
                    "weep.keymap.style",
                    Kind::Dropdown(KEYMAP_STYLES),
                    "\"table\"",
                ),
                // WEEP's own row: Fleet has no frame rate overlay (`frame_meter.rs`).
                described(
                    "Show the frame rate",
                    "weep.showFrameRate",
                    "true",
                    "Count the frames the window paints in a second, with the last frame's time, the longest of that second and a graph of the rate, in its corner",
                ),
                // WEEP's own row: Linux's caption drawn by WEEP (`window_frame.rs`).
                described(
                    "Custom title bar",
                    "weep.window.customTitleBar",
                    "true",
                    "On Linux, the toolbar is the window's title bar, with WEEP's own caption buttons, where the system allows it; off, the system's title bar",
                ),
                // WEEP's own rows: vim mode beyond the editor (`crate::vim`).
                described(
                    "Vim keys in lists",
                    "weep.vim.lists",
                    "true",
                    "With Vim emulation, j and k, gg and G, Ctrl+D and Ctrl+U and / move in the tools' lists and the Files tree, and Ctrl+W moves between the panels and the editor",
                ),
                described(
                    "Vim normal mode in fields",
                    "weep.vim.fields",
                    "true",
                    "With Vim emulation, Escape in a single-line field (find, Goto, the prompts) goes to normal mode; a second Escape closes it",
                ),
                // Empty: WEEP's own `vimrc`, else `~/.ideavimrc` (`vim_rc.rs`).
                item("Vim RC file", "weep.vim.rcFile", Kind::Text, "\"\""),
                described(
                    "Keep Vim state between runs",
                    "weep.vim.persistState",
                    "true",
                    "With Vim emulation, registers, file marks, the command and search histories and the last search and substitute are kept in vim-state in WEEP's config folder",
                ),
                // WEEP's own rows: Helix mode (`crate::helix`), beside vim's.
                described(
                    "Helix mode",
                    "weep.helix.enabled",
                    "false",
                    "The Helix editor's modal, selection-first editing in the editors; with Vim emulation on too, Helix mode is the one in use",
                ),
                described(
                    "Helix key hints",
                    "weep.helix.keyHints",
                    "true",
                    "With Helix mode, a popup of the keys that may follow a pending one (g, m, z, Space, Ctrl+W)",
                ),
                // Empty: WEEP's own `helix.toml`, else Helix's own config's keys.
                item("Helix config file", "weep.helix.configFile", Kind::Text, "\"\""),
                described(
                    "Helix keys in lists",
                    "weep.helix.lists",
                    "true",
                    "With Helix mode, j and k, gg and ge, Ctrl+D and Ctrl+U and / move in the tools' lists and the Files tree, and Ctrl+W moves between the panels and the editor",
                ),
                described(
                    "Keep Helix state between runs",
                    "weep.helix.persistState",
                    "true",
                    "With Helix mode, registers and the command and search histories are kept in helix-state in WEEP's config folder",
                ),
            ],
        }],
    },
    Section {
        title: "Editor",
        groups: &[
            Group {
                title: Some("Font"),
                items: &[
                    item(
                        "Font",
                        "editor.fontFamily",
                        Kind::Font {
                            same_as_editor: false,
                        },
                        "\"JetBrains Mono\"",
                    ),
                    item("Font size", "editor.fontSize", Kind::Number, "13.0"),
                    item("Line height", "editor.lineSpacing", Kind::Number, "1.7"),
                    check("Enable ligatures", "editor.ligatures", "true"),
                ],
            },
            Group {
                title: Some("Appearance"),
                items: &[
                    check("Enable soft wraps", "editor.softWrapEnabled", "false"),
                    item(
                        "Show whitespace",
                        "editor.renderWhitespace",
                        Kind::Dropdown(WHITESPACE),
                        "\"None\"",
                    )
                    .centred(),
                    check("Show indent guides", "editor.showIndentGuides", "true"),
                    described(
                        "Show code interlines",
                        "editor.showCodeVision",
                        "true",
                        "Show markers in the code with the number of usages and implementations (code vision)",
                    ),
                    described(
                        "Show inlay hints",
                        "editor.showInlayHints",
                        "true",
                        "Inlay hints provide additional information about your code, such as parameter names and variable types",
                    ),
                    described(
                        "Show sticky lines",
                        "editor.showStickyLines",
                        "true",
                        "Show the nested scopes at the top of the editor while scrolling",
                    ),
                    // Off, the bar shows only for a while after a scroll and
                    // under the pointer (`editor.rs`, `scrollbar.rs`).
                    check(
                        "Always show vertical scrollbar",
                        "editor.alwaysShowVerticalScrollbar",
                        "true",
                    ),
                    check(
                        "Always show horizontal scrollbar",
                        "editor.alwaysShowHorizontalScrollbar",
                        "false",
                    ),
                    check("Show inspections status in the top-right corner", "editor.showFileStatus", "true"),
                    check(
                        "Show Gradle / Maven project auto-import widget in the top-right corner",
                        "editor.showAutoImportWidget",
                        "true",
                    ),
                    check("Show run icons in the gutter", "editor.renderRunInGutter", "true"),
                    item(
                        "Line numbers",
                        "editor.lineNumbers",
                        Kind::Dropdown(LINE_NUMBERS),
                        "\"On\"",
                    )
                    .centred(),
                    check("Show visual guides", "editor.showVisualGuides", "true"),
                    guides(),
                    check(
                        "Show problems and documentation tooltip on hover",
                        "editor.showTooltipOnHover",
                        "true",
                    ),
                    item("Tooltip delay", "editor.hoverTooltipDelayMs", Kind::Number, "500")
                        .indented()
                        .enabled_if("editor.showTooltipOnHover", "true"),
                    // M8: a Fleet key with no row on Fleet 1.48's page; the
                    // label is the documentation's line.
                    check("Show breakpoints in the gutter", "editor.showBreakpoints", "true"),
                    // M9, WEEP's own rows (`docs/rust-tools.md`): Fleet has none of the three.
                    described(
                        "Show problems at line ends",
                        "weep.editor.showInlineProblems",
                        "true",
                        "Show a line's worst problem after its end, and the labels of the spans related to a problem",
                    ),
                    described(
                        "Show implementation and recursion marks in the gutter",
                        "weep.editor.showGutterMarks",
                        "true",
                        "Mark items that have implementations, items that implement a trait's, and recursive calls",
                    ),
                    // M12, WEEP's own: Fleet's code vision names no author.
                    described(
                        "Show the code author",
                        "weep.editor.showCodeAuthor",
                        "false",
                        "Name the author of most of a declaration's lines, from Git, in its code interline",
                    ),
                    check("Show coverage in the gutter", "weep.coverage.showInGutter", "true"),
                    // WEEP's own: the word at the caret, matches of the
                    // selection and the current line as VS Code or Fleet draw them.
                    item(
                        "Highlight the word at the caret like",
                        "weep.editor.highlightStyle",
                        Kind::Dropdown(HIGHLIGHT_STYLES),
                        "\"vscode\"",
                    )
                    .centred(),
                    // WEEP's own: the JetBrains IDEs' wash of the caret's row
                    // alone on a soft-wrapped line, or Fleet's of the line.
                    item(
                        "On a wrapped line, highlight",
                        "weep.editor.currentLineHighlight",
                        Kind::Dropdown(CURRENT_LINE_HIGHLIGHTS),
                        "\"row\"",
                    )
                    .centred(),
                    // WEEP's own, after Fleet's rows (so not beside "Enable soft
                    // wraps"): the marks at a soft wrap (the IDEs' soft
                    // wrap indicators, `editor/wrap_marks.rs`).
                    item(
                        "Show soft wrap marks",
                        "weep.editor.softWrapMarks",
                        Kind::Dropdown(SOFT_WRAP_MARKS),
                        "\"caretLine\"",
                    )
                    .centred(),
                    // WEEP's own: VS Code's `renderWhitespace` "selection".
                    described(
                        "Show whitespace in selected text",
                        "weep.editor.whitespaceInSelection",
                        "true",
                        "Show spaces and tabs inside a selection while Show whitespace is None",
                    ),
                    // WEEP's own: selected text dragged with the mouse.
                    described(
                        "Move selected text by dragging",
                        "weep.editor.dragAndDrop",
                        "true",
                        "Drag selected text to move it; hold Ctrl (Option on macOS) at the drop to copy it",
                    ),
                    // WEEP's own: the scroll bars' thumb, wider than Fleet's.
                    item(
                        "Scroll bar thumb",
                        "weep.scrollbar.thumb",
                        Kind::Dropdown(SCROLLBAR_THUMBS),
                        "\"wide\"",
                    )
                    .centred(),
                    // WEEP's own: the bar's marks are the problems' alone.
                    described(
                        "Mark typos and proofreading on the scroll bar",
                        "weep.editor.proofreadingMarks",
                        "false",
                        "Typos and grammar and style suggestions beside the errors and warnings",
                    ),
                ],
            },
            Group {
                title: Some("Code"),
                items: &[
                    item("Indent using", "editor.indentStyle", Kind::Dropdown(INDENT), "\"Spaces\"")
                        .centred(),
                    item("Tab size", "editor.tabSize", Kind::Number, "4"),
                    described(
                        "Automatically detect indentation based on file content",
                        "editor.autoDetectIndentation",
                        "true",
                        "Overrides tab size and indentation style settings",
                    ),
                    check("Auto-indent on code editing", "enableIndenter", "true"),
                    check("Reformat code on save", "editor.formatOnSave", "false"),
                    check("Remove trailing spaces on save", "trimTrailingSpacesOnSave", "true"),
                    check("Preselect symbol name on rename refactoring", "rename.selectOnRename", "true"),
                    described(
                        "Honor \"CamelHumps\" and \"snake_case\"",
                        "editor.honorCamelHumps",
                        "false",
                        "Treat word parts as separate words in camel- and snake-case identifiers and literals",
                    ),
                    // WEEP's own: the JetBrains IDEs' "Obsolete attribute"
                    // inspection (`workspace/markup_inspect.rs`).
                    item(
                        "Report obsolete HTML attributes",
                        "weep.html.obsoleteAttributes",
                        Kind::Dropdown(OBSOLETE_ATTRIBUTES),
                        "\"warning\"",
                    )
                    .centred(),
                ],
            },
            Group {
                title: Some("Tabs"),
                items: &[
                    check("Show editor tabs", "editor.showTabs", "true"),
                    item("Tab limit", "editor.tabLimit", Kind::Number, "10"),
                    check("Enable preview tab", "editor.previewTab", "true"),
                ],
            },
            Group {
                title: Some("Caret"),
                items: &[
                    check("Enable caret blinking", "editor.caretBlinkingEnabled", "true"),
                    check("Enable smooth caret animation", "editor.caretSmoothAnimation", "true"),
                    item("Caret shape", "editor.caretShape", Kind::Dropdown(CARETS), "\"Vertical\"")
                        .centred(),
                ],
            },
            Group {
                title: Some("New File"),
                items: &[
                    check(
                        "Create temporary file using New File action",
                        "createScratchOnNewFile",
                        "true",
                    ),
                    check(
                        "Suggest file templates for new files",
                        "editor.showFileTemplatesSuggestion",
                        "true",
                    ),
                ],
            },
            // Fleet's spellchecker has no row on Fleet's page (probed 2026-12-10:
            // "spell" finds nothing); these are WEEP's, at the owner's ask, the
            // switch on Fleet's own key and default, the labels estimates.
            Group {
                title: Some("Spelling"),
                items: &[
                    described(
                        "Check spelling",
                        "spellchecker.daemon.enable",
                        "false",
                        "Underline misspelled words in text files, Markdown, and the comments and strings of code",
                    ),
                    described(
                        "Correct common misspellings while typing",
                        "weep.autocorrect.enabled",
                        "true",
                        "In text files and Markdown, as a word is ended by a space or punctuation",
                    )
                    .indented()
                    .enabled_if("spellchecker.daemon.enable", "true"),
                    item("Custom dictionaries", "spellchecker.dictionaries.hunspell", Kind::Link, "[]"),
                    item("Autocorrect replacements", "weep.autocorrect.replacements", Kind::Link, "{}"),
                ],
            },
            // WEEP's own: a Markdown table's keys and handles (Fleet has
            // none; RustRover's Smart Keys, `editor/md_table.rs`). The
            // labels are WEEP's words.
            Group {
                title: Some("Markdown Tables"),
                items: &[
                    check(
                        "Move between cells with Tab and Shift+Tab",
                        "weep.markdown.tableCellNavigation",
                        "true",
                    ),
                    check(
                        "Add a row with Shift+Enter",
                        "weep.markdown.tableNewRow",
                        "true",
                    ),
                    described(
                        "Enter in a cell breaks the line with <br/>",
                        "weep.markdown.tableLineBreak",
                        "true",
                        "A table's row is one line; a new line would end the table",
                    ),
                    described(
                        "Format the table while typing",
                        "weep.markdown.tableFormatOnType",
                        "false",
                        "Pad every cell to its column's width, in tables whose rows all have both pipes",
                    ),
                    described(
                        "Line up the cells as drawn",
                        "weep.markdown.tableAlignVisually",
                        "true",
                        "Draw each cell as wide as its column's widest, the text left as it is",
                    ),
                    described(
                        "Show column and row handles",
                        "weep.markdown.tableHandles",
                        "true",
                        "A click on a handle opens the column's or row's toolbar",
                    ),
                ],
            },
            // WEEP's own: the toolbar over a Markdown selection
            // (`editor/md_select.rs`). The label is WEEP's words.
            Group {
                title: Some("Markdown"),
                items: &[
                    described(
                        "Show a toolbar over selected text",
                        "weep.markdown.selectionToolbar",
                        "true",
                        "Heading level, bold, italic, strikethrough, code, link and lists, over a selection made with the mouse",
                    ),
                    described(
                        "Fold link addresses",
                        "weep.markdown.foldLinks",
                        "true",
                        "A link's address is drawn as \u{2026}; a click on it opens the address",
                    ),
                ],
            },
            // M7: the Smart Mode rows. Fleet 1.48 shows no such group (the
            // 1.48.261 probe); the labels are estimates, the keys and
            // defaults from `documentation.yaml`.
            Group {
                title: Some("Smart Mode"),
                items: &[
                    described(
                        "Semantic highlighting",
                        "editor.semanticHighlighting",
                        "true",
                        "Highlight code based on its semantics, as the language server resolves it",
                    ),
                    item("Completion auto popup delay", "completion.autoPopupDelay", Kind::Number, "100"),
                    check("Rename symbol usages automatically when typing", "rename.autoRenameOnTyping", "true"),
                ],
            },
        ],
    },
    Section {
        title: "Tools",
        groups: &[
            Group {
                title: Some("Gradle"),
                items: &[check(
                    "Automatically import project model when build script is saved",
                    "gradle.autoImportOnSave",
                    "true",
                )],
            },
            Group {
                title: Some("Files"),
                items: &[
                    described(
                        "Enable compact folders",
                        "files.compactDirectories",
                        "true",
                        "Display nested subfolders in a compact, single-line view to save vertical space",
                    ),
                    check("Select open file in Files tool", "files.selectOpenedFile", "true"),
                    item(
                        "Open file on",
                        "files.openFileMode",
                        Kind::Dropdown(CLICKS),
                        "\"singleClick\"",
                    ),
                    item(
                        "Expand folder on",
                        "files.toggleFolderMode",
                        Kind::Dropdown(CLICKS),
                        "\"doubleClick\"",
                    ),
                    item("Exclude", "files.exclude", Kind::Link, "[\".DS_Store\", \".git\"]"),
                ],
            },
            Group {
                title: Some("Run and Debug"),
                items: &[
                    check("Show floating debug toolbar", "editor.showFloatingDebugPanel", "false"),
                    // M9, WEEP's own rows (`docs/rust-tools.md`).
                    item("Run tests with", "weep.tests.runner", Kind::Dropdown(TEST_RUNNERS), "\"cargo\""),
                    described(
                        "Don't step into the standard library",
                        "weep.debugger.skipStdlibInStepping",
                        "false",
                        "A step into std, core or alloc carries on out of it",
                    ),
                    described(
                        "Don't step into dependencies",
                        "weep.debugger.skipDependenciesInStepping",
                        "false",
                        "A step into a crate that Cargo.lock takes from a registry or git carries on out of it",
                    ),
                    described(
                        "Look up crates on crates.io",
                        "weep.cargo.registryLookups",
                        "false",
                        "On: the crate names you type or list in Cargo.toml are sent to crates.io to complete them and to show their versions. Off: WEEP sends nothing",
                    ),
                    // The web pack, WEEP's own row (`docs/web/package.md`).
                    described(
                        "Look up packages on the npm registry",
                        "weep.npm.registryLookups",
                        "false",
                        "On: the package names you type or list in package.json are sent to registry.npmjs.org to complete them and to show their versions. Off: WEEP sends nothing",
                    ),
                    // The Python pack, WEEP's own row (`docs/python.md`, rung 5).
                    described(
                        "Look up packages on PyPI",
                        "weep.pypi.registryLookups",
                        "false",
                        "On: the project names you list in pyproject.toml or a requirements file are sent to pypi.org to show their versions, unless the project names another index. Off: WEEP sends nothing",
                    ),
                    // The Go pack, WEEP's own row (`docs/go.md`, rung 5).
                    described(
                        "Look up modules on the Go module proxy",
                        "weep.go.registryLookups",
                        "false",
                        "On: the module paths you list in go.mod are sent to the module proxy GOPROXY names (proxy.golang.org by default) to show their versions, unless GOPRIVATE or GONOPROXY names them or go.mod replaces them with a folder. Off: WEEP sends nothing",
                    ),
                    // The C# and F# pack, WEEP's own row (`docs/csharp.md`, rung 5).
                    described(
                        "Look up packages on nuget.org",
                        "weep.nuget.registryLookups",
                        "false",
                        "On: the package ids you type or list in a project file are sent to nuget.org to complete them and to show their versions, unless a NuGet.Config or the project names another package source. Off: WEEP sends nothing",
                    ),
                    // The Java and Kotlin pack, WEEP's own row (`docs/java.md`, rung 5).
                    described(
                        "Look up artifacts on Maven Central",
                        "weep.maven.registryLookups",
                        "false",
                        "On: the coordinates you list in pom.xml, a Gradle build script or libs.versions.toml are sent to Maven Central (repo.maven.apache.org) to show their versions, unless the build names another repository or the version is a SNAPSHOT. Off: WEEP sends nothing",
                    ),
                    // The HTTP client, WEEP's own rows (`docs/http.md`),
                    // shown where a request file is.
                    described(
                        "Follow redirects in HTTP requests",
                        "weep.http.followRedirects",
                        "true",
                        "A request file's request goes on to the address a 3xx answer names. A request's own @no-redirect turns it off for that request",
                    ),
                    item("HTTP request timeout (seconds)", "weep.http.timeout", Kind::Number, "60.0"),
                    described(
                        "HTTP request bodies from outside the workspace",
                        "weep.http.filesOutsideWorkspace",
                        "false",
                        "On: a request's < file body may be any file you can read. Off: only a file inside the workspace",
                    ),
                    described(
                        "This machine's environment in HTTP requests",
                        "weep.http.systemEnvironment",
                        "false",
                        "On: {{$env.NAME}} in a request file is replaced by your environment variable NAME and sent. Off: such a request is not sent",
                    ),
                    item(
                        "Certificate authorities for HTTP requests (a PEM file)",
                        "weep.http.caFile",
                        Kind::Text,
                        "\"\"",
                    )
                    .describe("A file of certificates in PEM form: an HTTPS request trusts the authorities in it beside this system's own (a company's or a development authority, mkcert's). Empty: the authorities WEEP is built with"),
                ],
            },
            Group {
                title: Some("Git"),
                items: &[
                    check("Auto-fetch repositories", "git.autoFetch", "true"),
                    item("Auto-fetch interval", "git.fetchInterval", Kind::Number, "15.0")
                        .indented()
                        .enabled_if("git.autoFetch", "true"),
                    check("Show changes in the gutter", "editor.showLineStatus", "true"),
                    check("Show confirmation on push", "git.push.confirm", "true"),
                    check("Show confirmation on revert", "git.revert.confirm", "true"),
                    // A Fleet key with no row on Fleet 1.48's page.
                    check(
                        "Show conflicts in 3 sides view",
                        "git.enable3WayDiffView",
                        "false",
                    ),
                ],
            },
            Group {
                title: Some("Terminal"),
                items: &[
                    // Fleet's row writes `editor.fontFamily` (its bug, the
                    // 1.48.261 probe); WEEP's writes the key the row resets.
                    item(
                        "Font",
                        "terminal.fontFamily",
                        Kind::Font {
                            same_as_editor: true,
                        },
                        "\"Same as in the editor\"",
                    ),
                    item("Font size", "terminal.fontSize", Kind::Number, "13.0"),
                    item("Line height", "terminal.lineSpacing", Kind::Number, "1.7"),
                    item(
                        "Caret shape",
                        "terminal.caretShape",
                        Kind::Dropdown(TERMINAL_CARETS),
                        "\"Same as in the editor\"",
                    )
                    .centred(),
                    check("Clear terminal on ⌘K", "terminal.clearTerminalOnCmdK", "false"),
                    // Shown on Linux too, as Fleet does; it acts on macOS only.
                    check("Use ⌥ Option as Meta key", "terminal.useMacOptionAsMeta", "false"),
                    check("Focus editor on Esc", "terminal.enableFocusEditorOnEsc", "false"),
                    check("Copy to clipboard on selection", "terminal.copyOnSelection", "false"),
                    check("Terminal bell", "terminal.bell", "true"),
                    check("Launch terminal in new workspaces", "launchTerminalOnOpen", "false"),
                    check(
                        "Enable integration with the system shell",
                        "terminal.shellIntegration",
                        "true",
                    ),
                    check(
                        "Add JDK to JAVA_HOME and PATH",
                        "java.terminal.addJavaToolchain",
                        "true",
                    ),
                    // A new terminal's PATH starts with the workspace's
                    // `node_modules/.bin` where it has one (`workspace/terminals.rs`).
                    check(
                        "Add 'node_modules/.bin' to PATH",
                        "nodejs.terminal.addNodeModules",
                        "true",
                    ),
                    check(
                        "Activate Python virtual environment",
                        "python.terminal.activateVirtualEnv",
                        "true",
                    ),
                    item(
                        "Default profile",
                        "terminal.profile.default",
                        Kind::TerminalProfile,
                        DEFAULT_PROFILE,
                    ),
                    item("Terminal profiles", "terminal.profiles", Kind::Link, "[]"),
                    // WEEP's own, after Fleet's rows (M13).
                    described(
                        "Show program status on terminal tabs",
                        "weep.terminal.programStatus",
                        "true",
                        "Mark a tab when its program says that it is working, waiting for you, failed or done",
                    ),
                    described(
                        "Notify when a terminal's program needs you",
                        "weep.terminal.statusNotifications",
                        "false",
                        "Send a system notification when it waits, fails or is done and no WEEP window is active",
                    ),
                    item(
                        "Ask before closing a terminal",
                        "weep.terminal.confirmClose",
                        Kind::Dropdown(CONFIRM_CLOSE),
                        "\"automatic\"",
                    )
                    .centred(),
                    item(
                        "Keep a closed terminal running (seconds)",
                        "weep.terminal.undoCloseSeconds",
                        Kind::Number,
                        "60",
                    )
                    .describe("How long Reopen Closed Tab gets it back as it was; 0 ends it at once"),
                ],
            },
            Group {
                title: Some("Docker"),
                items: &[item(
                    "Docker executable",
                    "docker.executable.path",
                    Kind::Text,
                    "\"docker\"",
                )],
            },
            // M12, WEEP's own (`weep.todo.patterns`): the TODO tool's patterns.
            Group {
                title: Some("TODO"),
                items: &[link("Patterns", "weep.todo.patterns")],
            },
            // The databases pack, WEEP's own (`docs/databases.md`, revisit
            // step 10): a SQL file's run and its column-name hints.
            Group {
                title: Some("Databases"),
                items: &[
                    described(
                        "Run the whole file when the caret is in no statement",
                        "weep.database.runFileOutsideStatement",
                        "false",
                        "Run (Ctrl+Enter) with the caret on a blank line between statements runs every statement of the file, up to the first error",
                    ),
                    check(
                        "Show column names before INSERT values",
                        "weep.database.hints.insertValues",
                        "true",
                    )
                    .enabled_if("editor.showInlayHints", "true"),
                    check(
                        "Show column names before INSERT ... SELECT items",
                        "weep.database.hints.insertSelect",
                        "true",
                    )
                    .enabled_if("editor.showInlayHints", "true"),
                    check(
                        "Show the columns a * stands for",
                        "weep.database.hints.star",
                        "true",
                    )
                    .enabled_if("editor.showInlayHints", "true"),
                    check(
                        "Show the first query's column names in UNION, INTERSECT and EXCEPT",
                        "weep.database.hints.setOperations",
                        "true",
                    )
                    .enabled_if("editor.showInlayHints", "true"),
                    check(
                        "Show how many rows each side of a INNER JOIN meets",
                        "weep.database.hints.innerJoin",
                        "true",
                    )
                    .enabled_if("editor.showInlayHints", "true"),
                    check(
                        "Show how many rows each side of a LEFT JOIN meets",
                        "weep.database.hints.leftJoin",
                        "true",
                    )
                    .enabled_if("editor.showInlayHints", "true"),
                    check(
                        "Show how many rows each side of a RIGHT JOIN meets",
                        "weep.database.hints.rightJoin",
                        "true",
                    )
                    .enabled_if("editor.showInlayHints", "true"),
                    check(
                        "Show how many rows each side of a FULL JOIN meets",
                        "weep.database.hints.fullJoin",
                        "true",
                    )
                    .enabled_if("editor.showInlayHints", "true"),
                ],
            },
            // The databases pack's step 14, WEEP's own: the MCP server for
            // agents (`workspace/mcp.rs`). User settings only: a workspace's
            // file cannot turn it on or loosen a permission.
            Group {
                title: Some("Database Tools for Agents"),
                items: &[
                    described(
                        "Serve the database tools to agents",
                        "weep.database.mcp.enabled",
                        "false",
                        "An MCP server on 127.0.0.1 for agents started in WEEP's terminals",
                    ),
                    item(
                        "Read the schema",
                        "weep.database.mcp.permissions.readSchema",
                        Kind::Dropdown(AGENT_PERMISSIONS),
                        "\"ask\"",
                    )
                    .centred(),
                    item(
                        "Change the schema",
                        "weep.database.mcp.permissions.writeSchema",
                        Kind::Dropdown(AGENT_PERMISSIONS),
                        "\"ask\"",
                    )
                    .centred(),
                    item(
                        "Read data",
                        "weep.database.mcp.permissions.readData",
                        Kind::Dropdown(AGENT_PERMISSIONS),
                        "\"ask\"",
                    )
                    .centred(),
                    item(
                        "Change data",
                        "weep.database.mcp.permissions.writeData",
                        Kind::Dropdown(AGENT_PERMISSIONS),
                        "\"ask\"",
                    )
                    .centred(),
                ],
            },
        ],
    },
    Section {
        title: "Application",
        groups: &[
            Group {
                title: Some("Appearance"),
                items: &[
                    check("Enable UI animations", "animationEnabled", "true"),
                    check("Show key combinations when using shortcuts", "showShortcuts", "false"),
                    // Fleet's keys with no row on Fleet 1.48's page; the time
                    // is WEEP's own (`smooth_scroll.rs`).
                    described(
                        "Smooth scrolling",
                        "smoothScrolling",
                        "false",
                        "Animate the scroll of a mouse wheel's notch; a touchpad's scroll is left as it is",
                    ),
                    item(
                        "Smooth scrolling time, ms",
                        "weep.smoothScrolling.duration",
                        Kind::Number,
                        "150",
                    )
                    .indented()
                    .enabled_if("smoothScrolling", "true"),
                    item("Scroll sensitivity", "scrollSensitivity", Kind::Number, "1.0"),
                    // WEEP's own (`zoom.rs`): Fleet has no wheel zoom.
                    described(
                        "Zoom with Ctrl+mouse wheel",
                        "weep.mouseWheelZoom",
                        "true",
                        "Cmd on macOS. The text under the pointer, a split's editors or a terminal; with Alt (Option) too, the whole window",
                    ),
                ],
            },
            // WEEP's own (`docs/plugins.md`, step 6): the user's scope
            // alone, as every key that lets WEEP reach the network.
            Group {
                title: Some("Pack Index"),
                items: &[
                    described(
                        "Show packs from weep.cc's index",
                        "weep.packs.index.enable",
                        "false",
                        "On: the Plugins tab reads the list of packs at weep.cc/packs/index.json and offers to install them, each checked against its SHA-256. Off: WEEP sends nothing",
                    ),
                    item("Index address", "weep.packs.index.url", Kind::Text, "\"\"")
                        .describe("Empty: https://weep.cc/packs/index.json. Another must be HTTPS, or HTTP on this machine")
                        .indented()
                        .enabled_if("weep.packs.index.enable", "true"),
                ],
            },
            Group {
                title: Some("Status Bar"),
                items: &[
                    check(
                        "Show file language, encoding, and current line",
                        "editor.showFileDetails",
                        "true",
                    ),
                    check("Show navigation breadcrumbs", "editor.showNavBar", "true"),
                ],
            },
            Group {
                title: Some("Window"),
                items: &[
                    check("Reopen workspaces on startup", "restoreWorkspacesOnStartup", "true"),
                    check(
                        "Show startup page when closing the last workspace",
                        "showEmptyStateOnLastClosedWindow",
                        // WEEP's default, not Fleet's (`weep-settings::workbench`).
                        "false",
                    ),
                    // Fleet's words are "When enabled, hold ⌘Q or press it
                    // twice to quit"; WEEP asks in a dialog instead
                    // (`workspace/closing.rs`), so its own words.
                    described(
                        "Warn before quitting",
                        "warn.before.quitting",
                        "false",
                        "When enabled, quitting, or closing the last window when that quits, asks \"Quit WEEP?\" first",
                    ),
                ],
            },
        ],
    },
];

/// M10: the workspace scope (`settings-workspace-scope.png`,
/// `f-ws-*.png`, and the 1.48.261 probe): what Fleet's page shows for the
/// workspace's `.fleet/settings.json`, less the rows the module's comment
/// leaves out. Tools' "On reformat" shows in this scope alone, as Fleet's.
/// A pack's page (`docs/plugins.md`, step 5) is a section after these,
/// in this scope too: a workspace may set a pack's keys.
pub fn workspace_sections() -> &'static [Section] {
    with_packs(&WORKSPACE_SECTIONS, || {
        let mut sections = WORKSPACE_FIXED.to_vec();
        sections.insert(1, toolchains_section(&crate::pack::toolchain_kinds()));
        sections
    })
}

/// The user's scope: Fleet's pages ([`SECTIONS`]), then each pack's page
/// kept so far (`pack_shown::sections`), a section titled with the pack's
/// name.
pub fn global_sections() -> &'static [Section] {
    with_packs(&GLOBAL_SECTIONS, || SECTIONS.to_vec())
}

type Scoped = std::sync::Mutex<Option<(usize, &'static [Section])>>;
static GLOBAL_SECTIONS: Scoped = std::sync::Mutex::new(None);
static WORKSPACE_SECTIONS: Scoped = std::sync::Mutex::new(None);

/// A scope's sections with the packs' pages after them, made again (and
/// kept for the run) only when another pack's page was kept: a pack's
/// page is kept once a run, so this grows by a few sections at most.
fn with_packs(kept: &Scoped, fixed: impl FnOnce() -> Vec<Section>) -> &'static [Section] {
    let packs = crate::pack_shown::sections();
    let mut kept = kept.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((n, sections)) = *kept {
        if n == packs.len() {
            return sections;
        }
    }
    let mut sections = fixed();
    sections.extend(packs.iter().copied());
    let sections: &'static [Section] = Box::leak(sections.into_boxed_slice());
    *kept = Some((packs.len(), sections));
    sections
}

/// M12: the workspace scope's Toolchains section: the "Add toolchain"
/// link, then a titled row per toolchain kind the language table's rows
/// name (each shown only while a file of the kind is in the workspace).
/// Built once and kept for the program's life.
fn toolchains_section(kinds: &[&'static weep_toolchain::Kind]) -> Section {
    const ADD: &[Item] = &[link("Add toolchain", "toolchains")];
    let mut groups = vec![Group {
        title: None,
        items: ADD,
    }];
    // Fleet's kinds first (those Fleet keeps a list of in its settings,
    // Node.js), WEEP's own after (Rust), as its groups come after Fleet's
    // in every section; each part in the language table's order.
    let mut kinds = kinds.to_vec();
    kinds.sort_by_key(|k| k.list_key.is_none());
    for kind in kinds {
        let row = item(kind.name, "toolchains", Kind::Toolchain(kind.id), "null");
        groups.push(Group {
            title: Some(kind.name),
            items: Box::leak(Box::new([row])),
        });
    }
    Section {
        title: "Toolchains",
        groups: Box::leak(groups.into_boxed_slice()),
    }
}

/// The workspace scope's sections but Toolchains, which
/// [`workspace_sections`] puts second.
const WORKSPACE_FIXED: &[Section] = &[
    Section {
        title: "General",
        groups: &[Group {
            title: None,
            items: &[item(
                "Auto save",
                "autoSave",
                Kind::Dropdown(AUTO_SAVE),
                "\"OnFocus\"",
            )],
        }],
    },
    Section {
        title: "Editor",
        groups: &[
            Group {
                title: Some("Appearance"),
                items: &[guides()],
            },
            Group {
                title: Some("Code"),
                items: &[check(
                    "Reformat code on save",
                    "editor.formatOnSave",
                    "false",
                )],
            },
        ],
    },
    Section {
        title: "Tools",
        groups: &[
            Group {
                title: Some("Gradle"),
                items: &[check(
                    "Automatically import project model when build script is saved",
                    "gradle.autoImportOnSave",
                    "true",
                )],
            },
            ON_REFORMAT,
            Group {
                title: Some("Files"),
                items: &[item(
                    "Exclude",
                    "files.exclude",
                    Kind::Link,
                    "[\".DS_Store\", \".git\"]",
                )],
            },
        ],
    },
];

/// The label of a dropdown option for a JSON value, or the value's own text.
pub fn option_label(options: &[(&str, &str)], value: &serde_json::Value) -> String {
    for (json, label) in options {
        if let Ok(v) = serde_json::from_str::<serde_json::Value>(json) {
            if values_equal(&v, value) {
                return (*label).to_string();
            }
        }
    }
    match value {
        serde_json::Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}

/// Equality that treats `1` and `1.0` as the same number, and a number that
/// went through an f32 (1.100000023841858) as the one it was; compares strings
/// without case.
pub fn values_equal(a: &serde_json::Value, b: &serde_json::Value) -> bool {
    use serde_json::Value::*;
    match (a, b) {
        (Number(x), Number(y)) => {
            (x.as_f64().unwrap_or(f64::NAN) - y.as_f64().unwrap_or(f64::NAN)).abs() < 1e-6
        }
        (String(x), String(y)) => x.eq_ignore_ascii_case(y),
        _ => a == b,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Step 14: the agents' rows are the server's own keys, in the user's
    /// sections alone (a workspace's file cannot loosen them).
    #[test]
    fn the_agents_rows_are_the_servers_keys() {
        let user: Vec<&str> = items(SECTIONS).map(|i| i.key).collect();
        let workspace: Vec<&str> = items(workspace_sections()).map(|i| i.key).collect();
        for key in weep_mcp::permission::SETTINGS
            .iter()
            .chain([&weep_mcp::ENABLED])
        {
            assert!(user.contains(key), "{key}");
            assert!(!workspace.contains(key), "{key}");
        }
        for value in ["ask", "allow", "deny"] {
            assert!(AGENT_PERMISSIONS
                .iter()
                .any(|(v, _)| v.trim_matches('"') == value));
        }
    }

    fn items(sections: &[Section]) -> impl Iterator<Item = &Item> {
        sections
            .iter()
            .flat_map(|s| s.groups.iter().flat_map(|g| g.items.iter()))
    }

    /// In one scope: each default parses, a key has one row, a dropdown's
    /// default is among its options, and a row's `enabled` names a row of
    /// the same scope with a JSON value.
    fn check_scope(sections: &[Section]) {
        let mut keys = Vec::new();
        for i in items(sections) {
            let default: serde_json::Value =
                serde_json::from_str(i.default).unwrap_or_else(|e| panic!("{}: {e}", i.key));
            assert!(
                !keys.contains(&i.key) || i.key == "toolchains",
                "duplicate {}",
                i.key
            );
            keys.push(i.key);
            if let Kind::Dropdown(options) = i.kind {
                assert!(
                    options.iter().any(|(json, _)| {
                        values_equal(&serde_json::from_str(json).unwrap(), &default)
                    }),
                    "{}: default not among its options",
                    i.key
                );
            }
        }
        for i in items(sections) {
            if let Some(enable) = i.enabled {
                serde_json::from_str::<serde_json::Value>(enable.value)
                    .unwrap_or_else(|e| panic!("{}: {e}", i.key));
                assert!(keys.contains(&enable.key), "{}: {}", i.key, enable.key);
            }
        }
    }

    #[test]
    fn defaults_parse_and_keys_are_unique() {
        check_scope(SECTIONS);
        check_scope(workspace_sections());
        assert_eq!(option_label(ZOOMS, &serde_json::json!(1)), "100%");
        // What an f32 zoom written as f64 left in settings files.
        assert_eq!(option_label(ZOOMS, &serde_json::json!(1.1f32)), "110%");
    }

    #[test]
    fn the_on_reformat_rows_are_the_formatter_rows_keys_and_defaults() {
        let of = |key: &str| ON_REFORMAT.items.iter().find(|i| i.key == key);
        for row in weep_lang::formatters::FORMATTERS {
            let mode = of(row.mode_key).unwrap();
            assert_eq!(mode.default, row.mode_default_literal(), "{}", row.id);
            // A row whose mode is a boolean key is a checkbox.
            assert_eq!(
                row.mode_switch,
                matches!(mode.kind, Kind::Checkbox),
                "{}",
                row.id
            );
            assert_eq!(
                row.binary_key.is_some(),
                row.binary_key.and_then(of).is_some()
            );
            if let Some(params) = row.params_key {
                assert_eq!(
                    of(params).unwrap().enabled,
                    Some(Enable {
                        key: row.mode_key,
                        value: "true",
                        equal: true
                    })
                );
            }
            // A tool with no glob key has no glob row.
            let Some(glob) = row.glob_key.map(|key| of(key).unwrap()) else {
                continue;
            };
            assert_eq!(
                glob.default,
                format!("\"{}\"", row.glob_default),
                "{}",
                row.id
            );
            // A glob is greyed while its tool's mode is Never.
            assert_eq!(
                glob.enabled,
                Some(Enable {
                    key: row.mode_key,
                    value: "\"Disabled\"",
                    equal: false
                })
            );
        }
        assert!(ON_REFORMAT.items.iter().all(|i| formatting_key(i.key)));
        assert!(!formatting_key("editor.formatOnSave"));
    }

    #[test]
    fn the_workspace_scope_uses_the_global_keys() {
        // Pack pages kept by other tests running at once (`pack_shown`'s)
        // are in both scopes: the global scope is read after the workspace's
        // so it has every page the workspace's has.
        let workspace = workspace_sections();
        let global: Vec<&Item> = items(global_sections()).collect();
        for i in items(workspace) {
            // On reformat is the workspace scope's alone, as Fleet's.
            if formatting_key(i.key) {
                assert!(!global.iter().any(|g| g.key == i.key), "{}", i.key);
                continue;
            }
            if i.key == "toolchains" {
                continue;
            }
            let g = global
                .iter()
                .find(|g| g.key == i.key)
                .unwrap_or_else(|| panic!("{} is not a key of the Global scope", i.key));
            assert_eq!(g.default, i.default, "{}", i.key);
        }
        // Fleet's order of sections in the workspace scope.
        let titles: Vec<&str> = workspace_sections().iter().map(|s| s.title).collect();
        assert_eq!(titles[..4], ["General", "Toolchains", "Editor", "Tools"]);
        // Fleet's Node.js group before WEEP's own Rust one.
        let groups: Vec<&str> = workspace_sections()[1]
            .groups
            .iter()
            .filter_map(|g| g.title)
            .collect();
        let at = |name: &str| groups.iter().position(|g| *g == name);
        assert!(at("Node.js").unwrap() < at("Rust").unwrap(), "{groups:?}");
    }

    #[test]
    fn fleets_rows_come_before_weeps_own() {
        // General's Fleet part ends at Vim emulation.
        let general: Vec<&str> = SECTIONS[0].groups[0].items.iter().map(|i| i.key).collect();
        let vim = general
            .iter()
            .position(|k| *k == "vimEmulationEnabled")
            .unwrap();
        assert!(general[vim + 1..].iter().all(|k| k.starts_with("weep.")));
        assert!(general[..vim].iter().all(|k| !k.starts_with("weep.")));
        // In every group, no Fleet row after one of WEEP's own.
        for s in SECTIONS {
            for g in s.groups {
                let first_own = g.items.iter().position(|i| i.key.starts_with("weep."));
                if let Some(at) = first_own {
                    assert!(
                        g.items[at..]
                            .iter()
                            .all(|i| i.key.starts_with("weep.") || !fleets_row(i.key)),
                        "{:?}",
                        g.title
                    );
                }
            }
        }
        // Groups of WEEP's alone after Fleet's.
        let titles =
            |s: usize| -> Vec<&str> { SECTIONS[s].groups.iter().filter_map(|g| g.title).collect() };
        assert_eq!(
            titles(1),
            [
                "Font",
                "Appearance",
                "Code",
                "Tabs",
                "Caret",
                "New File",
                "Spelling",
                "Markdown Tables",
                "Markdown",
                "Smart Mode"
            ]
        );
        assert_eq!(
            titles(2),
            [
                "Gradle",
                "Files",
                "Run and Debug",
                "Git",
                "Terminal",
                "Docker",
                "TODO",
                "Databases",
                "Database Tools for Agents"
            ]
        );
    }

    /// Fleet keys some row of WEEP's shows though Fleet's page has none.
    fn fleets_row(key: &str) -> bool {
        ![
            "editor.showBreakpoints",
            "smoothScrolling",
            "scrollSensitivity",
            "git.enable3WayDiffView",
            "spellchecker.dictionaries.hunspell",
        ]
        .contains(&key)
    }
}
