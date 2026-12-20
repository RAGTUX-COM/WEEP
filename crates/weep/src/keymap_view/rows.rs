//! The Keymap tab's rows as plain data.
//!
//! Fleet's style (`Row`): every action WEEP answers to, the bound ones
//! first, each part by its ids' order, as Fleet's tab lists them ("AI |
//! Generate Code...", "Alternative Confirm", "Apply Primary Quick Fix",
//! "Arrow Down", ...; the probe, "Settings menu and Keymap"), its title
//! with its group ("Debug | Step Into"), and every chord the keymap bound
//! now gives it, in the keymap's order, as Fleet writes them ("Ctrl+F4",
//! "Ctrl+W"). A query keeps the rows whose title or id holds each of its
//! words; a recorded chord keeps the rows bound to it.
//!
//! The table style (`Entry`, a table as VS Code's Keyboard Shortcuts editor has it): one
//! entry per binding and per removal entry, with its `weep.when`, source
//! and precedence, then one per action left unbound. [`Query`] reads the
//! field as VS Code's editor does (words, `@source:`, `@command:`, a quoted
//! chord), [`entries_bound_to`] keeps a recorded chord's entries, and
//! [`by_precedence`] orders them as the app binds them, the latest first:
//! the one that wins among those heard in the same context.

use weep_keymap::{Keymap, Platform, Source};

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

/// One row of the table style (`weep.keymap.style` "table"): a binding, a
/// removal entry, or an action with no binding.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    /// The action's id as [`Row::id`] names it (an alias the keymap used
    /// shown under that id).
    pub id: &'static str,
    /// The id as the keymap entry spelt it (`tabs/close-tab`).
    pub spelt: String,
    pub title: String,
    /// Fleet's spelling of the chord; none for an unbound action's row.
    pub chord: Option<String>,
    /// The entry's `weep.when`.
    pub when: Option<String>,
    /// The contexts the app's table hears the action in, for a binding
    /// with no `weep.when` (`keymap::contexts_of`).
    pub contexts: Vec<&'static str>,
    /// None for an unbound action's row.
    pub source: Option<Source>,
    /// A removal entry (`-action`): it binds nothing, it takes `chord` away.
    pub removed: bool,
    /// The entry's place in the merged keymap (`weep_keymap::Resolved::
    /// index`): a higher one wins over a lower in the same context. None
    /// for an unbound action's row.
    pub precedence: Option<usize>,
}

impl Entry {
    /// What the When cell says: the `weep.when`, else the table's contexts.
    pub fn when_text(&self) -> String {
        match &self.when {
            Some(w) => w.clone(),
            None => crate::keymap::contexts_text(&self.contexts),
        }
    }
}

/// The table's entries: every binding and removal `keymap` gives the
/// actions of `ids` (by any of their spellings, `aliases`) on `platform`,
/// then a row for each action left with no binding; the bound ones in the
/// order of [`rows`] (by id), each action's in the keymap's order, its
/// removals after its bindings.
pub fn entries(
    ids: &[&'static str],
    aliases: impl Fn(&str) -> &'static [&'static str],
    contexts: impl Fn(&str) -> Vec<&'static str>,
    keymap: &Keymap,
    platform: Platform,
) -> Vec<Entry> {
    let resolved = keymap.resolved(platform);
    let removals = keymap.removals(platform);
    let id_of = |action: &str| -> Option<&'static str> {
        ids.iter()
            .copied()
            .find(|id| *id == action || aliases(id).contains(&action))
    };
    let mut bound: Vec<Entry> = Vec::new();
    for r in &resolved {
        let Some(id) = id_of(&r.action) else { continue };
        bound.push(Entry {
            id,
            spelt: r.action.clone(),
            title: title(id),
            chord: Some(r.chord.clone()),
            when: r.when.clone(),
            contexts: contexts(id),
            source: Some(r.source),
            removed: false,
            precedence: Some(r.index),
        });
    }
    for r in &removals {
        let Some(id) = id_of(&r.action) else { continue };
        bound.push(Entry {
            id,
            spelt: format!("-{}", r.action),
            title: title(id),
            chord: Some(r.chord.clone()),
            when: r.when.clone(),
            contexts: contexts(id),
            source: Some(r.source),
            removed: true,
            precedence: Some(r.index),
        });
    }
    // By id, a binding before a removal, each in the keymap's order.
    bound.sort_by(|a, b| {
        a.id.cmp(b.id)
            .then(a.removed.cmp(&b.removed))
            .then(a.precedence.cmp(&b.precedence))
    });
    let mut unbound: Vec<Entry> = ids
        .iter()
        .filter(|id| !bound.iter().any(|e| e.id == **id && !e.removed))
        .map(|id| Entry {
            id,
            spelt: id.to_string(),
            title: title(id),
            chord: None,
            when: None,
            contexts: contexts(id),
            source: None,
            removed: false,
            precedence: None,
        })
        .collect();
    unbound.sort_by(|a, b| a.id.cmp(b.id));
    bound.extend(unbound);
    bound
}

/// What the table's search field asks for (VS Code's syntax): plain words,
/// each in the title or the id; `@source:default|preset|weep|user` (several
/// widen); `@command:<id>`, the id exactly; and a chord in double quotes,
/// exactly that keybinding, in Fleet's spelling (`"ctrl-w"`) or as the tab
/// prints it (`"Ctrl+W"`). An unclosed quote runs to the end.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Query {
    pub words: Vec<String>,
    pub sources: Vec<Source>,
    pub command: Option<String>,
    pub chord: Option<String>,
}

impl Query {
    pub fn parse(text: &str) -> Query {
        let mut q = Query::default();
        let mut rest = text;
        while let Some(start) = rest.find('"') {
            q.take_words(&rest[..start]);
            let after = &rest[start + 1..];
            let (chord, next) = match after.find('"') {
                Some(end) => (&after[..end], &after[end + 1..]),
                None => (after, ""),
            };
            let chord = chord.trim();
            if !chord.is_empty() {
                q.chord = Some(chord.to_string());
            }
            rest = next;
        }
        q.take_words(rest);
        q
    }

    fn take_words(&mut self, text: &str) {
        for word in text.split_whitespace() {
            let lower = word.to_lowercase();
            if let Some(source) = lower.strip_prefix("@source:") {
                match source {
                    "default" => self.sources.push(Source::Default),
                    "preset" => self.sources.push(Source::Preset),
                    "weep" => self.sources.push(Source::Weep),
                    "user" => self.sources.push(Source::User),
                    // An unknown or half-typed source keeps nothing out.
                    _ => {}
                }
            } else if let Some(id) = word.strip_prefix("@command:") {
                if !id.is_empty() {
                    self.command = Some(id.to_string());
                }
            } else {
                self.words.push(lower);
            }
        }
    }

    /// Whether `entry` is one the query keeps.
    pub fn matches(&self, entry: &Entry, platform: Platform) -> bool {
        let title = entry.title.to_lowercase();
        let spelt = entry.spelt.trim_start_matches('-');
        self.words.iter().all(|w| {
            title.contains(w.as_str())
                || entry.id.contains(w.as_str())
                || spelt.contains(w.as_str())
        }) && (self.sources.is_empty() || entry.source.is_some_and(|s| self.sources.contains(&s)))
            && self
                .command
                .as_deref()
                .is_none_or(|c| entry.id == c || spelt == c)
            && self.chord.as_deref().is_none_or(|q| {
                entry
                    .chord
                    .as_deref()
                    .is_some_and(|c| chord_is(c, q, platform))
            })
    }
}

/// Whether the typed `query` names `chord` (Fleet's spelling): the same
/// text either way, case aside, or the same keys once `+` is read as `-`.
fn chord_is(chord: &str, query: &str, platform: Platform) -> bool {
    if query.eq_ignore_ascii_case(chord)
        || query.eq_ignore_ascii_case(&crate::keymap::presentable(chord))
    {
        return true;
    }
    let fleet = query
        .split_whitespace()
        .map(|stroke| stroke.to_lowercase().replace('+', "-"))
        .collect::<Vec<_>>()
        .join(" ");
    weep_keymap::same_chord(chord, &fleet, platform)
}

/// The entries the field's `text` leaves, by index, in `entries`' order.
pub fn filter_entries(entries: &[Entry], text: &str, platform: Platform) -> Vec<usize> {
    let query = Query::parse(text);
    entries
        .iter()
        .enumerate()
        .filter(|(_, e)| query.matches(e, platform))
        .map(|(i, _)| i)
        .collect()
}

/// The entries on the chord of `keystroke` (a key press as gpui reports
/// it), as [`bound_to`] finds rows: a sequence's by its first stroke too.
pub fn entries_bound_to(entries: &[Entry], keystroke: &str, platform: Platform) -> Vec<usize> {
    let pressed = weep_keymap::chord_from_gpui(keystroke, platform);
    entries
        .iter()
        .enumerate()
        .filter(|(_, e)| {
            e.chord.as_deref().is_some_and(|chord| {
                weep_keymap::chord_to_gpui_on(chord, platform)
                    .map(|k| weep_keymap::chord_from_gpui(&k, platform))
                    .is_some_and(|c| c == pressed || c.split(' ').next() == Some(pressed.as_str()))
            })
        })
        .map(|(i, _)| i)
        .collect()
}

/// `shown` (indices into `entries`) by precedence, the latest bound first
/// and the unbound actions last, ties in the order they were in ("Sort by
/// Precedence"). This is the order the app binds in, which decides
/// between bindings heard in the same context; gpui first prefers the
/// binding whose context lies deepest under the focus (the focused
/// editor's over the workspace's), which no order of the table can say.
pub fn by_precedence(entries: &[Entry], shown: &mut [usize]) {
    shown.sort_by_key(|&i| std::cmp::Reverse(entries[i].precedence.map(|p| p + 1).unwrap_or(0)));
}

/// What the Source cell says: "Default", the preset's title, "WEEP",
/// "User"; nothing for an unbound action.
pub fn source_text(source: Option<Source>, preset_title: &str) -> String {
    match source {
        None => String::new(),
        Some(Source::Default) => "Default".into(),
        Some(Source::Preset) => preset_title.into(),
        Some(Source::Weep) => "WEEP".into(),
        Some(Source::User) => "User".into(),
    }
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

    #[test]
    fn entries_are_one_per_binding_and_removal_with_source_and_when() {
        let mut k = keymap();
        k.merge(
            Keymap::parse(
                r#"{"keymap": [
                    {"key": "f11", "action": "-debug/step-into"},
                    {"key": "f7", "action": "debug/step-into", "weep.when": "Editor"}
                ]}"#,
            )
            .unwrap()
            .with_source(Source::User),
        );
        let ctx = |id: &str| {
            if id == "copy" {
                vec!["Editor"]
            } else {
                vec!["Workspace"]
            }
        };
        let e = entries(IDS, aliases, ctx, &k, Platform::Linux);
        let got: Vec<(&str, Option<&str>, bool, Option<Source>)> = e
            .iter()
            .map(|e| (e.id, e.chord.as_deref(), e.removed, e.source))
            .collect();
        let d = Some(Source::Default);
        let u = Some(Source::User);
        assert_eq!(
            got,
            [
                ("close-tab", Some("ctrl-f4"), false, d),
                ("close-tab", Some("ctrl-w"), false, d),
                ("close-tab", Some("ctrl-w"), false, d),
                ("copy", Some("ctrl-c"), false, d),
                ("copy", Some("ctrl-insert"), false, d),
                ("debug/step-into", Some("f7"), false, u),
                ("debug/step-into", Some("f11"), true, u),
                ("ai/generate-code", None, false, None),
            ]
        );
        // The alias's own entry keeps its spelling.
        assert_eq!(e[1].spelt, "tabs/close-tab");
        assert_eq!(e[5].when_text(), "Editor");
        assert_eq!(e[3].when_text(), "Editor");
        assert_eq!(e[0].when_text(), "Workspace");
        assert_eq!(e[5].precedence, Some(8));
        assert_eq!(e[7].precedence, None);
    }

    /// The entries of `entries_are_one_per_...`'s keymap: the user's F7
    /// under `Editor` and F11 taken from Step Into.
    fn table() -> Vec<Entry> {
        let mut k = keymap();
        k.merge(
            Keymap::parse(
                r#"{"keymap": [
                    {"key": "f11", "action": "-debug/step-into"},
                    {"key": "f7", "action": "debug/step-into", "weep.when": "Editor"}
                ]}"#,
            )
            .unwrap()
            .with_source(Source::User),
        );
        entries(IDS, aliases, |_| vec!["Workspace"], &k, Platform::Linux)
    }

    #[test]
    fn a_query_parses_sources_commands_and_a_quoted_chord() {
        let q = Query::parse(
            r#"Step @source:user @source:Preset @command:debug/step-into "Ctrl+K Ctrl+S" more"#,
        );
        assert_eq!(q.words, ["step", "more"]);
        assert_eq!(q.sources, [Source::User, Source::Preset]);
        assert_eq!(q.command.as_deref(), Some("debug/step-into"));
        assert_eq!(q.chord.as_deref(), Some("Ctrl+K Ctrl+S"));
        // Unclosed, and a half-typed source keeping nothing out.
        let q = Query::parse(r#"@source: "ctrl-w"#);
        assert!(q.sources.is_empty() && q.words.is_empty());
        assert_eq!(q.chord.as_deref(), Some("ctrl-w"));
        assert_eq!(Query::parse(""), Query::default());
    }

    #[test]
    fn the_table_filters_by_words_source_command_and_chord() {
        let e = table();
        let l = Platform::Linux;
        let got = |q: &str| -> Vec<(&str, Option<&str>)> {
            filter_entries(&e, q, l)
                .into_iter()
                .map(|i| (e[i].id, e[i].chord.as_deref()))
                .collect()
        };
        assert_eq!(got("").len(), e.len());
        assert_eq!(
            got("@source:user"),
            [
                ("debug/step-into", Some("f7")),
                ("debug/step-into", Some("f11"))
            ]
        );
        assert_eq!(got("@source:user step"), got("@source:user"));
        assert!(got("@source:preset").is_empty());
        // Unbound rows have no source.
        assert!(got("@source:default generate").is_empty());
        assert_eq!(got("@command:copy").len(), 2);
        // The id finds every spelling's entries, an alias only its own; an
        // id only part-typed is no command.
        assert_eq!(got("@command:close-tab").len(), 3);
        assert_eq!(
            got("@command:tabs/close-tab"),
            [("close-tab", Some("ctrl-w"))]
        );
        assert!(got("@command:close").is_empty());
        // A chord in either spelling, its modifiers in any order.
        assert_eq!(
            got(r#""Ctrl+W""#),
            [("close-tab", Some("ctrl-w")), ("close-tab", Some("ctrl-w"))]
        );
        assert_eq!(got(r#""ctrl-w""#), got(r#""Ctrl+W""#));
        assert_eq!(
            got(r#""ctrl+insert" copy"#),
            [("copy", Some("ctrl-insert"))]
        );
        assert!(got(r#""ctrl-shift-w""#).is_empty());
        // A removal is found by the chord it takes away.
        assert_eq!(got(r#""F11""#), [("debug/step-into", Some("f11"))]);
        // Recorded keys.
        let bound: Vec<&str> = entries_bound_to(&e, "ctrl-insert", l)
            .into_iter()
            .map(|i| e[i].id)
            .collect();
        assert_eq!(bound, ["copy"]);
    }

    #[test]
    fn precedence_puts_the_winning_binding_first_and_unbound_last() {
        let e = table();
        let mut shown: Vec<usize> = (0..e.len()).collect();
        by_precedence(&e, &mut shown);
        let got: Vec<(Option<&str>, Option<usize>)> = shown
            .iter()
            .map(|&i| (e[i].chord.as_deref(), e[i].precedence))
            .collect();
        assert_eq!(
            got,
            [
                (Some("f7"), Some(8)),
                (Some("f11"), Some(7)),
                (Some("ctrl-insert"), Some(5)),
                (Some("ctrl-c"), Some(4)),
                (Some("ctrl-w"), Some(2)),
                (Some("ctrl-w"), Some(1)),
                (Some("ctrl-f4"), Some(0)),
                (None, None),
            ]
        );
        assert_eq!(source_text(Some(Source::Preset), "VS Code"), "VS Code");
        assert_eq!(source_text(Some(Source::Weep), "VS Code"), "WEEP");
        assert_eq!(source_text(None, "VS Code"), "");
    }
}
