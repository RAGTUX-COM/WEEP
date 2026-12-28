//! What the engine hands an app: effects, the key hints, the prompt, a
//! config's remappings, the tree's objects, and a selection the app made.

mod common;

use common::Run;
use std::ops::Range as Span;
use weep_helix::*;

fn actions(run: &Run) -> Vec<String> {
    run.effects
        .iter()
        .filter_map(|e| match e {
            Effect::Action(id) => Some(id.clone()),
            _ => None,
        })
        .collect()
}

#[test]
fn space_mode_is_weep_actions_by_their_ids() {
    for (keys, id) in [
        ("<space>f", "goto/file"),
        ("<space>b", "goto/recent-file"),
        ("<space>s", "goto/symbol-in-file"),
        ("<space>S", "goto/symbol"),
        ("<space>d", "weep/problems/jump-to-tool"),
        ("<space>a", "quick-fixes"),
        ("<space>r", "rename"),
        ("<space>k", "show-documentation"),
        ("<space>/", "search/jump-to-tool"),
        ("<space>?", "goto/action"),
        ("<space>Gb", "debug/toggle-breakpoint"),
        ("<space>Gc", "debug/resume"),
        ("gr", "find-usages"),
        ("gy", "go-to-type-declaration"),
        ("]d", "editor/go-to-next-problem"),
        ("[d", "editor/go-to-previous-problem"),
        ("<C-c>", "comment-line"),
        (":fmt<ret>", "reformat-code"),
        (":config-open<ret>", "weep/helix/edit-config"),
    ] {
        let mut run = Run::new("one two\n");
        run.keys(keys);
        assert_eq!(actions(&run), vec![id.to_string()], "{keys}");
    }
}

#[test]
fn the_command_line_and_the_window_keys_are_effects() {
    let effect = |keys: &str| {
        let mut run = Run::new("one\n");
        run.keys(keys);
        run.effects.clone()
    };
    assert_eq!(
        effect(":w<ret>"),
        vec![Effect::Write {
            path: None,
            force: false
        }]
    );
    assert_eq!(
        effect(":w a.txt<ret>"),
        vec![Effect::Write {
            path: Some("a.txt".into()),
            force: false
        }]
    );
    assert_eq!(effect(":q<ret>"), vec![Effect::Close { force: false }]);
    assert_eq!(effect(":q!<ret>"), vec![Effect::Close { force: true }]);
    assert_eq!(effect(":wq<ret>"), vec![Effect::WriteClose]);
    assert_eq!(effect(":x<ret>"), vec![Effect::WriteClose]);
    assert_eq!(effect(":bn<ret>"), vec![Effect::NextTab(1)]);
    assert_eq!(effect(":bp<ret>"), vec![Effect::NextTab(-1)]);
    assert_eq!(effect("gn"), vec![Effect::NextTab(1)]);
    assert_eq!(
        effect(":o b.rs<ret>"),
        vec![Effect::Edit {
            path: Some("b.rs".into()),
            force: false
        }]
    );
    assert_eq!(
        effect(":vs<ret>"),
        vec![Effect::Split {
            vertical: true,
            path: None
        }]
    );
    assert_eq!(
        effect("<C-w>v"),
        vec![Effect::Split {
            vertical: true,
            path: None
        }]
    );
    assert_eq!(
        effect("<C-w>s"),
        vec![Effect::Split {
            vertical: false,
            path: None
        }]
    );
    assert_eq!(effect("<C-w>q"), vec![Effect::Close { force: false }]);
    assert_eq!(effect("<C-w>l"), vec![Effect::Focus(Focus::Right)]);
    assert_eq!(effect("<space>wh"), vec![Effect::Focus(Focus::Left)]);
    assert_eq!(effect("gd"), vec![Effect::GotoDeclaration]);
    assert_eq!(
        effect(":theme dark<ret>"),
        vec![Effect::OptionSet {
            name: "theme".into(),
            value: "dark".into()
        }]
    );
    assert!(matches!(effect(":nope<ret>")[..], [Effect::Error(_)]));
}

#[test]
fn a_pending_key_gives_its_hints() {
    let mut run = Run::new("one\n");
    assert_eq!(run.hx.info(&run.view), None);
    run.keys("g");
    let info = run.hx.info(&run.view).unwrap();
    assert_eq!(info.title, "Goto");
    assert!(
        info.rows
            .contains(&("g".into(), "Goto line number <n> else file start".into())),
        "{info:?}"
    );
    assert!(info.rows.contains(&("e".into(), "Goto last line".into())));
    assert_eq!(run.view.pending_keys(), "g");
    run.keys("e");
    assert_eq!(run.hx.info(&run.view), None);
    run.keys("m");
    assert_eq!(run.hx.info(&run.view).unwrap().title, "Match");
    run.keys("i");
    assert!(run
        .hx
        .info(&run.view)
        .unwrap()
        .title
        .starts_with("Match inside"));
    run.keys("<esc><space>");
    assert_eq!(run.hx.info(&run.view).unwrap().title, "Space");
    run.keys("w");
    assert_eq!(run.hx.info(&run.view).unwrap().title, "Window");
    run.keys("<esc>3\"a");
    assert_eq!(run.view.pending_keys(), "\"a3");
    run.keys("<esc>:set auto-info false<ret>g");
    assert_eq!(run.hx.info(&run.view), None);
}

#[test]
fn the_prompt_is_shown_with_its_name() {
    let mut run = Run::new("one two\n");
    run.keys(":wq");
    let line = run.view.command_line().unwrap();
    assert_eq!(
        (line.prefix, line.text.as_str(), line.caret),
        (':', "wq", 2)
    );
    run.keys("<esc>%s");
    let line = run.view.command_line().unwrap();
    assert_eq!((line.prefix, line.text.as_str()), ('s', "elect:"));
    run.keys("o");
    assert_eq!(run.view.command_line().unwrap().text, "elect:o");
    // The selection is shown while typed, and Escape puts the old one back.
    assert_eq!(run.shown(), "^o|*ne tw^o|\n");
    run.keys("<esc>");
    assert_eq!(run.shown(), "^one two\n|");
    assert!(run.view.command_line().is_none());
}

#[test]
fn modes_name_and_shape_themselves() {
    let mut run = Run::new("one\n");
    assert_eq!(
        (run.view.mode_name(), run.hx.caret_shape(&run.view)),
        ("NOR", CaretShape::Block)
    );
    run.keys("v");
    assert_eq!(
        (run.view.mode_name(), run.hx.caret_shape(&run.view)),
        ("SEL", CaretShape::Underline)
    );
    run.keys("<esc>i");
    assert_eq!(
        (run.view.mode_name(), run.hx.caret_shape(&run.view)),
        ("INS", CaretShape::Bar)
    );
    run.keys("<esc>:set cursor-shape.insert block<ret>i");
    assert_eq!(run.hx.caret_shape(&run.view), CaretShape::Block);
}

#[test]
fn a_config_remaps_keys_and_says_what_it_passed_over() {
    let mut run = Run::new("one two three\n");
    let said = run.hx.load_config(
        r#"
theme = "onedark"

[editor]
scrolloff = 2
mouse = false
auto-info = false

[editor.cursor-shape]
insert = "underline"

[keys.normal]
X = "extend_line_above"
C-q = ":q!"
a = ["move_char_right", "insert_mode"]
D = "@wd"
Z = "no_such_command"
"C-S-esc" = "extend_line"

[keys.normal.g]
a = "goto_line_end"

[keys.normal."+"]
m = ":format"

[keys.insert]
j = { k = "normal_mode" }
"#,
        true,
    );
    assert_eq!(
        said,
        vec![
            "keys.normal.Z: WEEP's Helix mode has no command no_such_command".to_string(),
            "[editor] options WEEP's Helix mode does not take: mouse".to_string(),
            "Not read: theme".to_string(),
        ]
    );
    assert_eq!(run.hx.options.scrolloff, 2);
    assert!(!run.hx.options.auto_info);
    assert_eq!(run.hx.options.shape_insert, CaretShape::Underline);
    run.keys("ga");
    assert_eq!(run.shown(), "one two thre^e|\n");
    // The rest of `g` is still there.
    run.keys("gh");
    assert_eq!(run.shown(), "^o|ne two three\n");
    run.keys("D");
    assert_eq!(run.shown(), "^t|wo three\n");
    run.keys("aX<esc>");
    assert_eq!(run.text(), "tXwo three\n");
    run.keys("ijk");
    assert_eq!(run.view.mode(), Mode::Normal);
    assert_eq!(run.text(), "tXwo three\n");
    run.keys("ijx<esc>");
    assert_eq!(run.text(), "tXjxwo three\n");
    run.keys("<C-q>");
    assert_eq!(run.effects, vec![Effect::Close { force: true }]);
    run.keys("+m");
    assert_eq!(run.effects, vec![Effect::Action("reformat-code".into())]);
    // A broken file changes nothing.
    assert_eq!(run.hx.load_config("[keys", true).len(), 1);
    run.keys("ga");
    assert_eq!(run.shown(), "tXjxwo thre^e|\n");
    run.hx.reset_config();
    assert!(run.hx.options.auto_info);
    // Helix's own file: its keys alone.
    let said = run.hx.load_config(
        "[editor]\nscrolloff = 9\n[keys.normal]\nq = \"goto_line_end\"\n",
        false,
    );
    assert!(said.is_empty(), "{said:?}");
    assert_eq!(run.hx.options.scrolloff, 5);
    run.keys("ghq");
    assert_eq!(run.shown(), "tXjxwo thre^e|\n");
}

/// A tree for the tests: nodes as nested ranges.
#[derive(Default)]
struct Tree {
    nodes: Vec<Span<usize>>,
    functions: Vec<Span<usize>>,
    /// Entries, elements and tests are one list here, with their insides.
    objects: Vec<Span<usize>>,
    insides: Vec<Span<usize>>,
}

impl Syntax for Tree {
    fn expand(&self, range: Span<usize>) -> Option<Span<usize>> {
        self.nodes
            .iter()
            .filter(|n| n.start <= range.start && n.end >= range.end && **n != range)
            .min_by_key(|n| n.len())
            .cloned()
    }
    fn shrink(&self, range: Span<usize>, at: usize) -> Option<Span<usize>> {
        self.nodes
            .iter()
            .filter(|n| range.start <= n.start && range.end >= n.end && **n != range)
            .filter(|n| n.end > at)
            .min_by_key(|n| (n.start, usize::MAX - n.len()))
            .cloned()
    }
    fn sibling(&self, range: Span<usize>, next: bool) -> Option<Span<usize>> {
        let parent = self.expand(range.clone())?;
        let mut kids: Vec<&Span<usize>> = self
            .nodes
            .iter()
            .filter(|n| self.expand((*n).clone()).as_ref() == Some(&parent))
            .collect();
        kids.sort_by_key(|n| n.start);
        let at = kids.iter().position(|n| **n == range)?;
        if next {
            kids.get(at + 1)
        } else {
            at.checked_sub(1).and_then(|i| kids.get(i))
        }
        .map(|n| (*n).clone())
    }
    fn objects(&self, kind: ObjectKind) -> Vec<Span<usize>> {
        match kind {
            ObjectKind::Function => self.functions.clone(),
            ObjectKind::Entry | ObjectKind::Element | ObjectKind::Test => self.objects.clone(),
            _ => Vec::new(),
        }
    }
    fn objects_inside(&self, _: ObjectKind) -> Vec<Span<usize>> {
        self.insides.clone()
    }
    fn siblings(&self, range: Span<usize>) -> Vec<Span<usize>> {
        let node = if self.nodes.contains(&range) {
            range.clone()
        } else {
            match self.expand(range.clone()) {
                Some(node) => node,
                None => return Vec::new(),
            }
        };
        let Some(parent) = self.expand(node) else {
            return Vec::new();
        };
        self.children(parent)
    }
    fn children(&self, range: Span<usize>) -> Vec<Span<usize>> {
        let mut kids: Vec<Span<usize>> = self
            .nodes
            .iter()
            .filter(|n| self.expand((*n).clone()).as_ref() == Some(&range))
            .cloned()
            .collect();
        kids.sort_by_key(|n| n.start);
        kids
    }
}

#[test]
fn the_tree_gives_nodes_and_functions() {
    //          0123456789012345678901
    let text = "fn a(x, yy) {}\nfn b() {}\n";
    let tree = Tree {
        nodes: vec![0..25, 0..14, 15..24, 4..11, 5..6, 8..10],
        functions: vec![0..14, 15..24],
        ..Default::default()
    };
    let run = |keys: &str| {
        let mut run = Run::new(text);
        run.keys_with(keys, Some(&tree), 0, 40);
        run.shown()
    };
    assert_eq!(run("5l<A-o>"), "fn a^(x, yy)| {}\nfn b() {}\n");
    assert_eq!(run("5l<A-o><A-o>"), "^fn a(x, yy) {}|\nfn b() {}\n");
    assert_eq!(run("5l<A-o><A-o><A-i>"), "fn a^(x, yy)| {}\nfn b() {}\n");
    assert_eq!(
        run("5l<A-o><A-o><A-i><A-i>"),
        "fn a(^x|, yy) {}\nfn b() {}\n"
    );
    // With nothing grown before, the node's first child.
    assert_eq!(run("xs\\(.*\\)<ret><A-i>"), "fn a(^x|, yy) {}\nfn b() {}\n");
    assert_eq!(run("5l<A-n>"), "fn a(x, ^yy|) {}\nfn b() {}\n");
    assert_eq!(run("5l<A-n><A-p>"), "fn a(^x|, yy) {}\nfn b() {}\n");
    assert_eq!(run("5l<A-o><A-o><A-n>"), "fn a(x, yy) {}\n^fn b() {}|\n");
    assert_eq!(run("5lmaf"), "^fn a(x, yy) {}|\nfn b() {}\n");
    assert_eq!(run("]f"), "fn a(x, yy) {}\n^fn b() {}|\n");
    assert_eq!(run("]f[f"), "|fn a(x, yy) {}^\nfn b() {}\n");
    // All siblings, all children (checked against hx 25.07.1 on a Rust
    // file: the named nodes, the commas between them left).
    assert_eq!(run("5l<A-a>"), "fn a(^x|*, ^yy|) {}\nfn b() {}\n");
    assert_eq!(run("5l<A-o><A-I>"), "fn a(^x|*, ^yy|) {}\nfn b() {}\n");
    assert_eq!(run("8l<A-a>"), "fn a(^x|, ^yy|*) {}\nfn b() {}\n");
    // A node with no children stays.
    assert_eq!(run("5l<A-I>"), "fn a(^x|, yy) {}\nfn b() {}\n");
    // Without a tree the keys say so and change nothing.
    let mut plain = Run::new(text);
    plain.keys("<A-o>");
    assert_eq!(plain.shown(), "^f|n a(x, yy) {}\nfn b() {}\n");
}

#[test]
fn a_selection_the_app_made_is_taken() {
    let mut run = Run::new("one two three\n");
    run.keys("w");
    // A click.
    run.editor
        .set_selections(vec![weep_text::Selection { anchor: 8, head: 8 }], 0);
    run.hx.observe(
        &mut run.view,
        &mut run.editor.buffer,
        &mut run.editor.cursor,
    );
    assert_eq!(run.shown(), "one two ^t|hree\n");
    // A drag.
    run.editor
        .set_selections(vec![weep_text::Selection { anchor: 4, head: 7 }], 0);
    run.keys("d");
    assert_eq!(run.text(), "one  three\n");
    // The app's own undo.
    run.editor.undo();
    run.keys("x");
    assert_eq!(run.text(), "one two three\n");
    assert_eq!(run.shown(), "^one two three\n|");
}

#[test]
fn the_keys_the_engine_takes() {
    let mut run = Run::new("one\n");
    let key = |s: &str| parse_keys(s)[0];
    assert!(run.hx.takes(&run.view, key("<A-o>")));
    assert!(run.hx.takes(&run.view, key("<C-w>")));
    assert!(!run.hx.takes(&run.view, key("<A-q>")));
    assert!(!run.hx.takes(&run.view, key("<C-g>")));
    run.keys("<A-q>");
    assert!(!run.consumed);
    run.keys("i");
    assert!(run.hx.takes(&run.view, key("<C-w>")));
    assert!(!run.hx.takes(&run.view, key("<A-o>")));
    let chords = run.hx.ctrl_chords(Mode::Normal);
    for c in ['a', 'x', 'w', 'o', 'i', 'd', 'u', 'f', 'b', 's', 'c'] {
        assert!(chords.contains(&c), "{c}");
    }
}

#[test]
fn registers_and_the_clipboard() {
    let mut run = Run::new("one two\n");
    run.keys("w<space>y");
    assert_eq!(run.clipboard.as_deref(), Some("one "));
    run.clipboard = Some("X".into());
    run.keys("<space>p");
    assert_eq!(run.text(), "one Xtwo\n");
    run.keys("\"+P");
    assert_eq!(run.text(), "one XXtwo\n");
    run.keys("\"ay");
    assert_eq!(run.hx.register('a'), Some(&["X".to_string()][..]));
    // The read-only registers.
    run.keys("gg\"%P");
    assert_eq!(run.text(), "/w/main.rsone XXtwo\n");
    run.keys("%s\\d|o<ret>\"#P");
    assert!(run.text().starts_with("/w/main.rs1one"), "{}", run.text());
}

#[test]
fn a_macro_is_recorded_and_shown() {
    let mut run = Run::new("a b c d\n");
    run.keys("Q");
    assert_eq!(run.hx.recording(), Some('@'));
    run.keys("wd");
    run.keys("Q");
    assert_eq!(run.hx.recording(), None);
    run.keys("2q");
    assert_eq!(run.text(), "d\n");
}

#[test]
fn page_keys_scroll_by_the_viewport() {
    let text: String = (0..100).map(|i| format!("{i}\n")).collect();
    let mut run = Run::new(&text);
    run.keys_with("<C-d>", None, 0, 20);
    let row = run
        .editor
        .buffer
        .offset_to_point(run.view.selections().0[0].cursor(&run.editor.buffer))
        .row;
    assert_eq!(row, 10);
    run.keys_with("<C-f>", None, 0, 20);
    let row = run
        .editor
        .buffer
        .offset_to_point(run.view.selections().0[0].cursor(&run.editor.buffer))
        .row;
    assert_eq!(row, 30);
    run.keys_with("zz", None, 0, 20);
    assert!(
        run.effects.contains(&Effect::ScrollCaret(ScrollTo::Center)),
        "{:?}",
        run.effects
    );
}

#[test]
fn entries_elements_and_tests_come_from_the_tree() {
    // As hx 25.07.1 does on this JSON: a pair or a list's element is the
    // entry, `mi` takes the pair's key or value under the cursor.
    //          0         1         2         3
    //          0123456789012345678901234567890123456
    let text = "{\"a\": 1, \"b\": [1, 2], \"c\": {\"d\": 3}}\n";
    let tree = Tree {
        objects: vec![1..7, 9..20, 15..16, 18..19, 22..35, 28..34],
        insides: vec![1..4, 6..7, 9..12, 14..20, 22..25, 27..35, 28..31, 33..34],
        ..Default::default()
    };
    let run = |keys: &str| {
        let mut run = Run::new(text);
        run.keys_with(keys, Some(&tree), 0, 40);
        run.keys("d");
        run.text()
    };
    assert_eq!(run("2lmie"), "{: 1, \"b\": [1, 2], \"c\": {\"d\": 3}}\n");
    assert_eq!(run("2lmae"), "{, \"b\": [1, 2], \"c\": {\"d\": 3}}\n");
    assert_eq!(run("]e"), "{, \"b\": [1, 2], \"c\": {\"d\": 3}}\n");
    assert_eq!(run("]e]e"), "{\"a\": 1, , \"c\": {\"d\": 3}}\n");
    assert_eq!(run("14lmae"), "{\"a\": 1, , \"c\": {\"d\": 3}}\n");
    assert_eq!(run("14lmie"), "{\"a\": 1, \"b\": , \"c\": {\"d\": 3}}\n");
    assert_eq!(
        run("15lmae"),
        "{\"a\": 1, \"b\": [, 2], \"c\": {\"d\": 3}}\n"
    );
    assert_eq!(run("15lmie"), "{\"a\": 1, \"b\": , \"c\": {\"d\": 3}}\n");
    assert_eq!(run("28lmae"), "{\"a\": 1, \"b\": [1, 2], \"c\": {}}\n");
    // Backward: the entry that ends nearest before the cursor.
    assert_eq!(run("gl[e"), "{\"a\": 1, \"b\": [1, 2], \"c\": {}}\n");
    assert_eq!(run("gl[e[e"), "{\"a\": 1, , \"c\": {\"d\": 3}}\n");
    assert_eq!(run("gl2[e"), "{\"a\": 1, , \"c\": {\"d\": 3}}\n");
    assert_eq!(run("v]e"), ", \"b\": [1, 2], \"c\": {\"d\": 3}}\n");
    // The same lists serve `x` and `T`.
    assert_eq!(run("]x"), run("]e"));
    assert_eq!(run("2lmaT"), run("2lmae"));
    assert_eq!(run("]T]T"), run("]e]e"));
    // No tree: said, nothing changed.
    let mut plain = Run::new(text);
    plain.keys("]e");
    assert_eq!(plain.messages().len(), 1);
    // No status of changes at hand: said.
    plain.keys("]g");
    assert_eq!(
        plain.messages(),
        vec!["Diff is not available in current buffer"]
    );
    plain.keys("mig");
    assert_eq!(plain.messages().len(), 1);
}

#[test]
fn the_jump_labels_are_data() {
    let mut run = Run::new("aa bb cc\ndd ee ff\ngg hh\n");
    // Two rows in view: the third row's words get no label.
    run.keys_with("gw", None, 0, 2);
    let labels = run.view.jump_labels(&run.editor.buffer);
    assert_eq!(
        labels,
        vec![
            (3, "aa".to_string()),
            (6, "ab".to_string()),
            (9, "ac".to_string()),
            (12, "ad".to_string()),
            (15, "ae".to_string())
        ]
    );
    assert_eq!(run.view.pending_keys(), "gw");
    // The first char typed: the second chars of those it begins, a char on.
    run.keys_with("a", None, 0, 2);
    assert_eq!(
        run.view.jump_labels(&run.editor.buffer)[0],
        (4, "a".to_string())
    );
    assert_eq!(run.view.jump_labels(&run.editor.buffer).len(), 5);
    run.keys_with("c", None, 0, 2);
    assert!(run.view.jump_labels(&run.editor.buffer).is_empty());
    assert_eq!(run.shown(), "aa bb cc\n^dd| ee ff\ngg hh\n");
    assert_eq!(run.view.pending_keys(), "");
    // `jump-label-alphabet`.
    run.keys(":set jump-label-alphabet xy<ret>gg");
    run.keys("gw");
    let labels: Vec<String> = run
        .view
        .jump_labels(&run.editor.buffer)
        .into_iter()
        .map(|l| l.1)
        .collect();
    assert_eq!(labels, ["xx", "xy", "yx", "yy"]);
    run.keys("yy");
    assert_eq!(run.shown(), "aa bb cc\ndd ^ee| ff\ngg hh\n");
    assert_eq!(run.hx.option("jump-label-alphabet").as_deref(), Some("xy"));
}

#[test]
fn j_and_k_go_by_the_rows_the_app_draws() {
    // A view 4 chars wide: a row every 4 chars of the one line.
    let mut run = Run::new("abcdefghij\nxy\n");
    let visual = |_: &weep_text::Buffer, at: usize, rows: isize, goal: Option<usize>| {
        let col = goal.unwrap_or(at % 4);
        let row = (at as isize / 4 + rows).clamp(0, 2) as usize;
        Some(((row * 4 + col).min(9), col))
    };
    let ctx = Context {
        visual: Some(&visual),
        ..Default::default()
    };
    let feed = |run: &mut Run, keys: &str| {
        for key in parse_keys(keys) {
            run.hx
                .feed_editor(&mut run.view, &mut run.editor, &ctx, key);
        }
        run.shown()
    };
    assert_eq!(feed(&mut run, "lj"), "abcde^f|ghij\nxy\n");
    assert_eq!(feed(&mut run, "j"), "abcdefghi^j|\nxy\n");
    assert_eq!(feed(&mut run, "2k"), "a^b|cdefghij\nxy\n");
    assert_eq!(feed(&mut run, "vj"), "a^bcdef|ghij\nxy\n");
    // Insert mode's arrows too.
    assert_eq!(feed(&mut run, "<esc>;i<down>X<esc>"), "abcdefghiX^j|\nxy\n");
    // `gj` is by text lines whatever the rows.
    assert_eq!(feed(&mut run, "gj"), "abcdefghiXj\nxy^\n|");
}

#[test]
fn the_second_passes_keys_are_effects() {
    let effect = |keys: &str| {
        let mut run = Run::new("src/main.rs two\n");
        run.keys(keys);
        run.effects.clone()
    };
    use Effect::*;
    assert_eq!(effect("<C-w>H"), vec![SwapSplit(weep_helix::Focus::Left)]);
    assert_eq!(effect("<C-w>J"), vec![SwapSplit(weep_helix::Focus::Down)]);
    assert_eq!(effect("<C-w>K"), vec![SwapSplit(weep_helix::Focus::Up)]);
    assert_eq!(
        effect("<space>wL"),
        vec![SwapSplit(weep_helix::Focus::Right)]
    );
    let open = OpenFile {
        path: "src/main.rs".into(),
        line: None,
        column: None,
    };
    // The new split holds what is opened and no second view of this file.
    let split = |vertical, what: Effect| {
        vec![SplitAlone {
            vertical,
            open: Box::new(what),
        }]
    };
    let edit = Edit {
        path: Some("b.rs".into()),
        force: false,
    };
    assert_eq!(effect("<C-w>f"), split(false, open.clone()));
    assert_eq!(effect("<C-w>F"), split(true, open));
    assert_eq!(effect("<C-w>ns"), split(false, NewTab(None)));
    assert_eq!(effect("<C-w>n<C-v>"), split(true, NewTab(None)));
    assert_eq!(effect(":vs b.rs<ret>"), split(true, edit.clone()));
    assert_eq!(effect(":hs b.rs<ret>"), split(false, edit));
    // `=` is the selection's, `:format` the file's.
    assert_eq!(effect("="), vec![FormatSelection]);
    assert_eq!(effect(":format<ret>"), vec![Action("reformat-code".into())]);
    assert_eq!(effect("zm"), vec![ScrollCaret(ScrollTo::Middle)]);
    assert_eq!(
        effect("<space>E"),
        vec![Action("files/jump-to-tool".into())]
    );
    assert_eq!(
        effect(":lsp-restart<ret>"),
        vec![Action("weep/smart/restart-servers".into())]
    );
    assert_eq!(
        effect("]D").last(),
        Some(&Action("editor/go-to-previous-problem".into()))
    );
    assert_eq!(
        effect("[D").last(),
        Some(&Action("editor/go-to-next-problem".into()))
    );
    // A Ctrl chord that goes on with the pending keys is the engine's.
    let mut run = Run::new("one\n");
    let key = |k: &str| parse_keys(k)[0];
    assert!(!run.hx.binds_pending(&run.view, key("<C-s>")));
    run.keys("<C-w>");
    assert!(run.hx.binds_pending(&run.view, key("<C-s>")));
    assert!(!run.hx.binds_pending(&run.view, key("<C-c>")));
    run.keys("n");
    assert!(run.hx.binds_pending(&run.view, key("<C-s>")));
    // The debug menu stays open until Escape.
    let mut run = Run::new("one\n");
    run.keys("<space>Gn");
    assert_eq!(run.effects, vec![Action("debug/step-over".into())]);
    assert_eq!(
        run.hx.info(&run.view).map(|i| i.title),
        Some("Debug".to_string())
    );
    run.keys("st");
    assert_eq!(run.effects, vec![Action("debug/jump-to-tool".into())]);
    run.keys("e");
    assert_eq!(
        run.effects,
        vec![Action("debug/breakpoints/jump-to-tool".into())]
    );
    run.keys("<esc>");
    assert_eq!(run.hx.info(&run.view), None);
    // `gm`: the file last changed that is not this one.
    let mut run = Run::new("one\n");
    run.keys("gm");
    assert_eq!(run.messages().len(), 1);
    run.keys("d");
    run.keys("gm");
    assert_eq!(run.messages().len(), 1, "this file alone was changed");
    let other = Context {
        file: Some("/w/other.rs"),
        ..Default::default()
    };
    for key in parse_keys("d") {
        run.hx
            .feed_editor(&mut run.view, &mut run.editor, &other, key);
    }
    let out = run
        .hx
        .feed_editor(&mut run.view, &mut run.editor, &other, parse_keys("g")[0]);
    assert!(out.effects.is_empty());
    let out = run
        .hx
        .feed_editor(&mut run.view, &mut run.editor, &other, parse_keys("m")[0]);
    assert_eq!(
        out.effects,
        vec![Edit {
            path: Some("/w/main.rs".into()),
            force: false
        }]
    );
}

#[test]
fn tab_completes_the_prompt() {
    let mut run = Run::new("one\n");
    let rows = |run: &Run| -> Vec<String> {
        run.view
            .completions()
            .map(|(rows, _)| rows.into_iter().map(|r| r.0).collect())
            .unwrap_or_default()
    };
    let line = |run: &Run| run.view.command_line().map(|c| c.text).unwrap_or_default();
    // Every command while nothing is typed; no list on a regex prompt.
    run.keys(":");
    assert_eq!(rows(&run).len(), TYPABLE.len());
    run.keys("<esc>/");
    assert_eq!(run.view.completions(), None);
    // A name by how it or an alias of it begins.
    run.keys("<esc>:wri");
    assert_eq!(
        rows(&run),
        [
            "write",
            "write!",
            "write-quit",
            "write-quit!",
            "write-all",
            "write-quit-all"
        ]
    );
    assert_eq!(
        run.view.completions().unwrap().0[0].1,
        "Write changes to disk"
    );
    run.keys("<tab>");
    assert_eq!(line(&run), "write");
    assert_eq!(run.view.completions().unwrap().1, Some(0));
    run.keys("<tab><tab>");
    assert_eq!(line(&run), "write-quit");
    run.keys("<S-tab>");
    assert_eq!(line(&run), "write!");
    // Typing narrows again.
    run.keys("<C-u>bc");
    assert_eq!(
        rows(&run),
        ["buffer-close", "buffer-close!", "buffer-close-others"]
    );
    run.keys("<C-u>estart");
    assert_eq!(rows(&run), ["lsp-restart"]);
    run.keys("<tab>");
    assert_eq!(line(&run), "lsp-restart");
    // A path: the folder's entries, a folder with its slash, dot files
    // only once a dot is typed.
    run.keys("<C-u>o ");
    assert_eq!(rows(&run), ["Cargo.lock", "Cargo.toml", "src/"]);
    run.keys("s<tab>");
    assert_eq!(line(&run), "o src/");
    assert_eq!(rows(&run), ["src/lib/", "src/main.rs"]);
    run.keys("<tab><tab>");
    assert_eq!(line(&run), "o src/main.rs");
    run.keys("<C-u>vs .");
    assert_eq!(rows(&run), [".git/"]);
    // Themes and options.
    run.keys("<C-u>theme d");
    assert_eq!(rows(&run), ["dark", "dark_purple"]);
    run.keys("<tab><tab><ret>");
    assert_eq!(
        run.effects,
        vec![Effect::OptionSet {
            name: "theme".into(),
            value: "dark_purple".into()
        }]
    );
    run.keys(":set s");
    assert_eq!(
        rows(&run),
        ["scrolloff", "search.smart-case", "search.wrap-around"]
    );
    run.keys("<C-u>toggle wrap");
    assert_eq!(rows(&run), ["search.wrap-around"]);
    run.keys("<tab> ");
    assert_eq!(line(&run), "toggle search.wrap-around ");
    assert_eq!(run.view.completions(), None);
    // A command with nothing to complete, and one WEEP has not.
    run.keys("<C-u>sort x");
    assert_eq!(run.view.completions(), None);
    run.keys("<C-u>nope x<tab>");
    assert_eq!(line(&run), "nope x");
    // The caret off the end: no list.
    run.keys("<C-u>wri<left>");
    assert_eq!(run.view.completions(), None);
}
