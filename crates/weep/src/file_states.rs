//! What Fleet shows for an open file's state (M10; the forms probe,
//! `docs/fleet-probe.md`, "Local history and banners"): no `banner.*` band,
//! but three forms of its own.
//!
//! - **Gone from disk**: the tab's title is struck through and nothing
//!   else changes; the text stays editable (`Document::is_gone`, the tab in
//!   `workspace.rs`).
//! - **Read-only**: typing shows a popup-coloured card under the caret's
//!   line, from the text column's start: a lock and "Read-only file.
//!   Changes cannot be made." It stays until dismissed or the caret moves
//!   (`editor/read_only.rs` draws it with [`read_only_card`]).
//! - **Too big**: do not load the file. Offer a bounded read-only preview
//!   alongside the file manager and system application.
//!
//! Sizes are `metrics::READ_ONLY_HINT_*` and `metrics::BIG_FILE_*`, measured
//! on the probe's shots. The tui skin draws the card as a box of three rows
//! (no lock: the mono font has none) and the empty state as centred rows.

use crate::assets::icon;
use crate::skin::Cell;
use crate::theme::{Metrics, Theme};
use gpui::{
    div, point, prelude::*, px, size, AnyElement, Bounds, BoxShadow, Pixels, Point, Size, Window,
};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// The card's words, Fleet's.
pub const READ_ONLY_TEXT: &str = "Read-only file. Changes cannot be made.";

pub const OPEN_ASSOCIATED: &str = "Open in associated application";

/// Whether the file cannot be written: no write permission bit is set
/// (`chmod 444`, a read-only attribute on Windows). A file only its owner
/// may write, owned by someone else, is not caught (estimate).
pub fn read_only(path: &Path) -> bool {
    std::fs::metadata(path).is_ok_and(|m| m.is_file() && m.permissions().readonly())
}

pub fn file_size(bytes: u64) -> String {
    const KB: u64 = 1024;
    const MB: u64 = KB * KB;
    let (unit, step) = if bytes >= MB {
        ("MB", MB)
    } else if bytes >= KB {
        ("KB", KB)
    } else {
        return format!("{bytes} B");
    };
    let value = bytes as f64 / step as f64;
    if value < 10. && !bytes.is_multiple_of(step) {
        format!("{value:.1} {unit}")
    } else {
        format!("{value:.0} {unit}")
    }
}

pub fn big_file_text(bytes: u64) -> String {
    format!(
        "The file is {} and can take some time to open.",
        file_size(bytes)
    )
}

const PREVIEW_BYTES: usize = weep_lang::Text::HEAD;

pub fn comparison_text(path: &Path, threshold: u64) -> anyhow::Result<String> {
    let file = std::fs::File::open(path)?;
    let too_large = "File too large to compare";
    anyhow::ensure!(file.metadata()?.len() < threshold, "{too_large}");
    let mut bytes = Vec::new();
    file.take(threshold).read_to_end(&mut bytes)?;
    anyhow::ensure!((bytes.len() as u64) < threshold, "{too_large}");
    anyhow::ensure!(!bytes.contains(&0), "Cannot compare binary files");
    let text = String::from_utf8(bytes).map_err(|_| anyhow::anyhow!("Not a UTF-8 text file"))?;
    Ok(match weep_text::normalise_endings(&text) {
        std::borrow::Cow::Owned(lf) => lf,
        std::borrow::Cow::Borrowed(_) => text,
    })
}

pub fn preview_label(bytes: u64) -> String {
    if bytes > PREVIEW_BYTES as u64 {
        format!("Preview first {}", file_size(PREVIEW_BYTES as u64))
    } else {
        "Preview text".into()
    }
}

pub fn read_preview(path: &Path) -> io::Result<(String, String)> {
    let (text, truncated) = preview_text(std::fs::File::open(path)?)?;
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let label = if truncated {
        format!("First {}", file_size(PREVIEW_BYTES as u64))
    } else {
        "Preview".into()
    };
    Ok((format!("{label} · {name}"), text))
}

fn preview_text(file: impl Read) -> io::Result<(String, bool)> {
    let mut bytes = Vec::new();
    file.take(PREVIEW_BYTES as u64 + 1)
        .read_to_end(&mut bytes)?;
    let truncated = bytes.len() > PREVIEW_BYTES;
    bytes.truncate(PREVIEW_BYTES);
    let binary = || io::Error::new(io::ErrorKind::InvalidData, "Not a UTF-8 text file");
    if bytes.contains(&0) {
        return Err(binary());
    }
    let text = match String::from_utf8(bytes) {
        Ok(text) => text,
        Err(e) if truncated && e.utf8_error().error_len().is_none() => {
            let end = e.utf8_error().valid_up_to();
            let mut prefix = e.into_bytes();
            prefix.truncate(end);
            String::from_utf8(prefix).map_err(|_| binary())?
        }
        Err(_) => return Err(binary()),
    };
    Ok((text, truncated))
}

pub fn reveal_text() -> String {
    format!("Open in {}", file_manager_name())
}

/// The `Name=` of a desktop entry's `[Desktop Entry]` group.
pub fn desktop_entry_name(text: &str) -> Option<String> {
    let mut in_entry = false;
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            in_entry = line == "[Desktop Entry]";
            continue;
        }
        if in_entry {
            if let Some(name) = line.strip_prefix("Name=") {
                let name = name.trim();
                return (!name.is_empty()).then(|| name.to_string());
            }
        }
    }
    None
}

/// The desktop's file manager by name: Finder, Explorer, else the default
/// handler of folders (`xdg-mime query default inode/directory`, its
/// desktop entry's name), else "File Manager". Read once.
pub fn file_manager_name() -> &'static str {
    static NAME: OnceLock<String> = OnceLock::new();
    NAME.get_or_init(|| {
        if cfg!(target_os = "macos") {
            return "Finder".into();
        }
        if cfg!(windows) {
            return "Explorer".into();
        }
        linux_file_manager().unwrap_or_else(|| "File Manager".into())
    })
}

fn linux_file_manager() -> Option<String> {
    let out = std::process::Command::new("xdg-mime")
        .args(["query", "default", "inode/directory"])
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .output()
        .ok()?;
    let entry = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if entry.is_empty() {
        return None;
    }
    let mut dirs: Vec<PathBuf> = Vec::new();
    match std::env::var_os("XDG_DATA_HOME") {
        Some(d) => dirs.push(PathBuf::from(d)),
        None => {
            if let Some(home) = std::env::var_os("HOME") {
                dirs.push(PathBuf::from(home).join(".local/share"));
            }
        }
    }
    let system =
        std::env::var("XDG_DATA_DIRS").unwrap_or_else(|_| "/usr/local/share:/usr/share".into());
    dirs.extend(
        system
            .split(':')
            .filter(|d| !d.is_empty())
            .map(PathBuf::from),
    );
    dirs.iter()
        .find_map(|d| std::fs::read_to_string(d.join("applications").join(&entry)).ok())
        .filter(|text| is_file_manager(text))
        .and_then(|text| desktop_entry_name(&text))
}

/// M10: whether a desktop entry says it is a file manager (`FileManager`
/// among its `Categories`). Without a desktop session's own default (no
/// `XDG_CURRENT_DESKTOP`, no `mimeapps.list` entry) `xdg-mime` answers the
/// first program that opens folders, RawTherapee on this machine, which is
/// no file manager: the link then says "File Manager".
pub fn is_file_manager(text: &str) -> bool {
    let mut in_entry = false;
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            in_entry = line == "[Desktop Entry]";
            continue;
        }
        if let Some(list) = line.strip_prefix("Categories=").filter(|_| in_entry) {
            return list.split(';').any(|c| c.trim() == "FileManager");
        }
    }
    false
}

/// Prefer the text column and the row below the caret.
pub fn read_only_card(
    view: Size<Pixels>,
    anchor: Bounds<Pixels>,
    theme: &Theme,
    m: &Metrics,
    window: &Window,
) -> AnyElement {
    let frame = px(m.read_only_hint_pad_left
        + m.icon_size
        + m.read_only_hint_gap
        + m.read_only_hint_pad_right
        + 2.);
    let (label, width) = [READ_ONLY_TEXT, "Read-only file", "Read-only"]
        .into_iter()
        .map(|s| (s, frame + px(theme.ui_text_width(s, window).ceil())))
        .find(|(_, w)| *w <= view.width)
        .unwrap_or(("", view.width));
    let min_height = theme.search_line_height(window).max(px(m.icon_size)) + px(2.);
    let room = anchor.top().max(view.height - anchor.bottom());
    let height = room
        .max(min_height)
        .min(px(m.read_only_hint_height))
        .min(view.height);
    let at = hint_origin(view, anchor, size(width, height));
    div()
        .id("read-only-hint")
        .absolute()
        .left(at.x)
        .top(at.y)
        .occlude()
        .w(width)
        .h(height)
        .flex()
        .items_center()
        .when(label.is_empty(), |d| d.justify_center())
        .when(label != READ_ONLY_TEXT, |d| {
            d.tooltip(crate::tooltip::Tooltip::text(READ_ONLY_TEXT))
        })
        .whitespace_nowrap()
        .map(|d| theme.ui_text(d))
        .text_color(theme.text_primary)
        .rounded(px(m.read_only_hint_radius))
        .border_1()
        .border_color(theme.popup_border)
        .bg(theme.popup_bg)
        .shadow(vec![BoxShadow {
            color: theme.shadow_medium,
            offset: point(px(0.), px(m.popup_shadow_offset_y)),
            blur_radius: px(m.popup_shadow_blur),
            spread_radius: px(0.),
            inset: false,
        }])
        .child(icon(
            "expui/general/locked",
            m.icon_size,
            theme.icon_primary,
        ))
        .when(!label.is_empty(), |d| {
            d.pl(px(m.read_only_hint_pad_left))
                .gap(px(m.read_only_hint_gap))
                .child(label)
        })
        .into_any_element()
}

fn hint_origin(view: Size<Pixels>, anchor: Bounds<Pixels>, hint: Size<Pixels>) -> Point<Pixels> {
    let above = anchor.top();
    let below = view.height - anchor.bottom();
    let y = if hint.height <= below || below >= above {
        anchor.bottom()
    } else {
        above - hint.height
    };
    point(
        anchor.left().min(view.width - hint.width).max(px(0.)),
        y.min(view.height - hint.height).max(px(0.)),
    )
}

/// The read-only card in the tui skin: a box of three rows, the words one
/// cell in, its top-left cell at `at`.
pub fn read_only_card_tui(at: Point<Pixels>, theme: &Theme, m: Metrics, cell: Cell) -> AnyElement {
    let cols = Cell::text_cols(READ_ONLY_TEXT) + 4;
    div()
        .absolute()
        .left(at.x)
        .top(at.y)
        .occlude()
        .child(crate::skin::boxed(
            cell,
            cols,
            3,
            Vec::new(),
            Vec::new(),
            div()
                .pl(px(cell.w))
                .whitespace_nowrap()
                .text_color(theme.text_primary)
                .child(READ_ONLY_TEXT)
                .into_any_element(),
            theme.popup_bg,
            theme.popup_border,
            theme,
            m,
        ))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn comparisons_require_a_complete_text_and_use_editor_line_endings() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("old.txt");
        assert!(comparison_text(&file, 8).is_err());
        std::fs::write(&file, "").unwrap();
        assert_eq!(comparison_text(&file, 8).unwrap(), "");
        std::fs::write(&file, "a\r\nб\r\n").unwrap();
        assert_eq!(comparison_text(&file, 8).unwrap(), "a\nб\n");
        assert!(comparison_text(&file, 7).is_err());
        for bytes in [&b"txt\0dat"[..], b"bad\xff"] {
            std::fs::write(&file, bytes).unwrap();
            assert!(comparison_text(&file, 8).is_err());
        }
    }

    #[test]
    fn preview_reads_only_the_prefix_and_stops_before_a_split_character() {
        let mut bytes = vec![b'x'; PREVIEW_BYTES - 2];
        bytes.extend("🍎 pears".as_bytes());
        let mut rest = bytes.as_slice();
        let (text, partial) = preview_text(&mut rest).unwrap();
        assert!(partial);
        assert_eq!(text, "x".repeat(PREVIEW_BYTES - 2));
        assert_eq!(rest, &bytes[PREVIEW_BYTES + 1..]);
        let exact = vec![b'y'; PREVIEW_BYTES];
        assert!(!preview_text(exact.as_slice()).unwrap().1);
        for invalid in [&b"txt\0dat"[..], b"bad\xffbytes", b"tail\xf0\x9f"] {
            assert!(preview_text(invalid).is_err());
        }
    }

    #[test]
    fn read_only_hint_stays_next_to_the_line_inside_the_pane() {
        let height = px(25.);
        let pane = size(px(300.), px(125.));
        let hint = size(px(270.), px(40.));
        let at = |x, y| {
            hint_origin(
                pane,
                Bounds::new(point(px(x), px(y)), size(px(1.), height)),
                hint,
            )
        };
        assert_eq!(at(55., 0.), point(px(30.), px(25.)));
        assert_eq!(at(20., 60.), point(px(20.), px(85.)));
        assert_eq!(at(55., 100.), point(px(30.), px(60.)));
        assert_eq!(at(-50., 110.), point(px(0.), px(70.)));
    }

    #[test]
    fn sizes_read_as_fleet_prints_them() {
        assert_eq!(file_size(0), "0 B");
        assert_eq!(file_size(6), "6 B");
        assert_eq!(file_size(1024), "1 KB");
        assert_eq!(file_size(1536), "1.5 KB");
        assert_eq!(file_size(2600048), "2.5 MB");
        assert_eq!(file_size(20 * 1024 * 1024), "20 MB");
        assert_eq!(
            big_file_text(63_000_000),
            "The file is 60 MB and can take some time to open."
        );
    }

    #[test]
    fn desktop_entry_names() {
        let text = "[Desktop Entry]\nType=Application\nName=Dolphin\nName[de]=Dolphin\n";
        assert_eq!(desktop_entry_name(text).as_deref(), Some("Dolphin"));
        let actions = "[Desktop Action new]\nName=New Window\n[Desktop Entry]\nName=Files\n";
        assert_eq!(desktop_entry_name(actions).as_deref(), Some("Files"));
        assert_eq!(desktop_entry_name("Name=Loose\n"), None);
    }

    #[test]
    fn only_a_file_manager_names_the_link() {
        let dolphin =
            "[Desktop Entry]\nName=Dolphin\nCategories=Qt;KDE;System;FileTools;FileManager;\n";
        assert!(is_file_manager(dolphin));
        let photos = "[Desktop Entry]\nName=RawTherapee\nCategories=Graphics;Photography;\n";
        assert!(!is_file_manager(photos));
        assert!(!is_file_manager("[Desktop Entry]\nName=Loose\n"));
    }

    #[test]
    fn read_only_follows_the_permission_bits() {
        let dir = std::env::temp_dir().join(format!("weep-file-states-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("f.txt");
        std::fs::write(&file, "x").unwrap();
        assert!(!read_only(&file));
        let mut perms = std::fs::metadata(&file).unwrap().permissions();
        perms.set_readonly(true);
        std::fs::set_permissions(&file, perms.clone()).unwrap();
        assert!(read_only(&file));
        #[allow(clippy::permissions_set_readonly_false)]
        perms.set_readonly(false);
        std::fs::set_permissions(&file, perms).unwrap();
        assert!(!read_only(&dir.join("missing")));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
