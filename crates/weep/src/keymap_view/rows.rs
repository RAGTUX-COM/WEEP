//! The Keymap tab's rows as plain data: every action WEEP answers to, the
//! bound ones first, each part by its ids' order, as Fleet's tab lists them
//! ("AI | Generate Code...", "Alternative Confirm", "Apply Primary Quick
//! Fix", "Arrow Down", ...; the probe, "Settings menu and Keymap"),
//! its title with its group ("Debug | Step Into"), and every chord the
//! keymap bound now gives it, in the keymap's order, as Fleet writes them
//! ("Ctrl+F4", "Ctrl+W"). A query keeps the rows whose title or id holds
//! each of its words; a recorded chord keeps the rows bound to it.

use weep_keymap::{Keymap, Platform};

/// One row of the tab.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    /// The action's id, as the keymap file names it.
    pub id: &'static str,
    /// "Debug | Step Into".
    pub title: String,
    /// Fleet's spelling of each chord (`ctrl-shift-f4`), in the keymap's
    /// order, each once.
    pub chords: Vec<String>,
}

/// A group's name as the row's title starts with it: the id's first part,
/// "AI" for `ai/`, else capitalised. The ids whose title already says it
/// (Go to File, a tab's own actions) and the editor's, which Fleet's tab
/// lists bare ("Move Caret Left"), have none.
fn group(id: &str) -> Option<String> {
    let (head, _) = id.split_once('/')?;
    match head {
        "goto" | "tabs" | "editor" | "weep" | "files" | "search" => None,
        "ai" => Some("AI".into()),
        "lsp" => Some("LSP".into()),
        "sql" => Some("SQL".into()),
        "csv" => Some("CSV".into()),
        _ => {
            let mut c = head.chars();
            let first = c.next()?;
            Some(first.to_uppercase().collect::<String>() + c.as_str())
        }
    }
}

/// The title a row shows: its group, a bar, the action's title.
pub fn title(id: &str) -> String {
    let name = crate::keymap::action_title(id);
    match group(id) {
        Some(g) if !name.starts_with(&g) => format!("{g} | {name}"),
        _ => name,
    }
}

/// The rows of `ids` (each with its other spellings, `aliases`) and the
/// chords `keymap` binds them to on `platform`: the bound ones by id,
/// then the unbound ones by id.
pub fn rows(
    ids: &[&'static str],
    aliases: impl Fn(&str) -> &'static [&'static str],
    keymap: &Keymap,
    platform: Platform,
) -> Vec<Row> {
    let resolved = keymap.resolved(platform);
    let mut rows: Vec<Row> = ids
        .iter()
        .map(|id| {
            let names = aliases(id);
            let mut chords: Vec<String> = Vec::new();
            for r in resolved
                .iter()
                .filter(|r| r.action == *id || names.contains(&r.action.as_str()))
            {
                if !chords.contains(&r.chord) {
                    chords.push(r.chord.clone());
                }
            }
            Row {
                id,
                title: title(id),
                chords,
            }
        })
        .collect();
    rows.sort_by(|a, b| {
        a.chords
            .is_empty()
            .cmp(&b.chords.is_empty())
            .then(a.id.cmp(b.id))
    });
    rows
}

/// The rows `query` leaves: each of its words in the title or the id,
/// case aside.
pub fn filter<'a>(rows: &'a [Row], query: &str) -> Vec<&'a Row> {
    let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
    rows.iter()
        .filter(|r| {
            let title = r.title.to_lowercase();
            words
                .iter()
                .all(|w| title.contains(w.as_str()) || r.id.contains(w.as_str()))
        })
        .collect()
}

/// The rows bound to `keystroke` (a key press as gpui reports it) on
/// `platform`, the chords compared in Fleet's spelling (modifiers in one
/// order, Linux's shift-folded symbols unfolded); a sequence's rows by its
/// first chord too.
pub fn bound_to<'a>(rows: &'a [Row], keystroke: &str, platform: Platform) -> Vec<&'a Row> {
    let pressed = weep_keymap::chord_from_gpui(keystroke, platform);
    let same = |chord: &str| {
        weep_keymap::chord_to_gpui_on(chord, platform)
            .map(|k| weep_keymap::chord_from_gpui(&k, platform))
            .is_some_and(|c| c == pressed || c.split(' ').next() == Some(pressed.as_str()))
    };
    rows.iter()
        .filter(|r| r.chords.iter().any(|c| same(c)))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const IDS: &[&str] = &["debug/step-into", "close-tab", "ai/generate-code", "copy"];

    fn keymap() -> Keymap {
        Keymap::parse(
            r#"{"keymap": [
                {"key": "ctrl-f4", "action": "close-tab"},
                {"linux": "ctrl-w", "action": "tabs/close-tab"},
                {"key": "ctrl-w", "action": "close-tab"},
                {"key": "f11", "action": "debug/step-into"},
                {"key": "ctrl-c", "action": "copy"},
                {"key": "ctrl-insert", "action": "copy"},
                {"mac": "cmd-c", "action": "copy"}
            ]}"#,
        )
        .unwrap()
    }

    fn aliases(id: &str) -> &'static [&'static str] {
        match id {
            "close-tab" => &["tabs/close-tab"],
            _ => &[],
        }
    }

    #[test]
    fn rows_go_by_id_with_every_chord_once_and_their_aliases() {
        let rows = rows(IDS, aliases, &keymap(), Platform::Linux);
        let ids: Vec<&str> = rows.iter().map(|r| r.id).collect();
        // The unbound one last.
        assert_eq!(
            ids,
            ["close-tab", "copy", "debug/step-into", "ai/generate-code"]
        );
        assert_eq!(rows[3].chords, Vec::<String>::new());
        assert_eq!(rows[0].chords, ["ctrl-f4", "ctrl-w"]);
        assert_eq!(rows[1].chords, ["ctrl-c", "ctrl-insert"]);
        let mac = super::rows(IDS, aliases, &keymap(), Platform::Mac);
        // `key` is every platform's that names none of its own.
        assert_eq!(mac[1].chords, ["ctrl-c", "ctrl-insert", "cmd-c"]);
        assert_eq!(mac[0].chords, ["ctrl-f4", "ctrl-w"]);
    }

    #[test]
    fn titles_carry_their_group() {
        assert_eq!(title("debug/step-into"), "Debug | Step Into");
        assert_eq!(title("ai/generate-code"), "AI | Generate Code");
        assert_eq!(title("close-tab"), "Close Tab");
        assert_eq!(title("goto/file"), "Go to File");
    }

    #[test]
    fn a_query_matches_words_of_the_title_or_the_id() {
        let rows = rows(IDS, aliases, &keymap(), Platform::Linux);
        let ids = |q: &str| filter(&rows, q).iter().map(|r| r.id).collect::<Vec<_>>();
        assert_eq!(ids("debug step"), ["debug/step-into"]);
        assert_eq!(ids("CLOSE"), ["close-tab"]);
        assert_eq!(ids("generate-code"), ["ai/generate-code"]);
        assert_eq!(ids("").len(), 4);
        assert!(ids("nothing").is_empty());
    }

    #[test]
    fn a_recorded_chord_finds_its_rows() {
        let rows = rows(IDS, aliases, &keymap(), Platform::Linux);
        let ids = |k: &str| {
            bound_to(&rows, k, Platform::Linux)
                .iter()
                .map(|r| r.id)
                .collect::<Vec<_>>()
        };
        assert_eq!(ids("ctrl-w"), ["close-tab"]);
        assert_eq!(ids("ctrl-insert"), ["copy"]);
        assert_eq!(ids("super-w"), Vec::<&str>::new());
        assert!(ids("ctrl-q").is_empty());
    }
}
