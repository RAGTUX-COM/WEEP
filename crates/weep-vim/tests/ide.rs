//! What normal mode hands the app: its actions by id, the folds, the file
//! and the URL under the caret; and the change list it keeps itself.

mod common;
use common::*;
use weep_vim::*;

fn effects(before: &str, keys: &str) -> Vec<Effect> {
    let mut r = Run::new(before);
    r.keys(keys);
    r.effects.clone()
}

fn action(id: &str) -> Effect {
    Effect::Action(id.to_string())
}

#[test]
fn actions_by_id() {
    let cases = [
        ("K", vec![action("show-documentation")]),
        ("gr", vec![action("find-usages")]),
        ("gy", vec![action("go-to-type-declaration")]),
        ("]d", vec![action("editor/go-to-next-problem")]),
        ("[d", vec![action("editor/go-to-previous-problem")]),
        (
            "2]d",
            vec![
                action("editor/go-to-next-problem"),
                action("editor/go-to-next-problem"),
            ],
        ),
        ("3K", vec![action("show-documentation"); 3]),
        // Normal mode's only: an operator or visual mode beeps.
        ("dK", vec![Effect::Beep]),
        ("d]d", vec![Effect::Beep]),
        ("dgr", vec![Effect::Beep]),
        ("vK", vec![Effect::Beep]),
        ("vgy", vec![Effect::Beep]),
    ];
    for (keys, want) in cases {
        assert_eq!(effects("|ab", keys), want, "{keys}");
    }
    // `gI` stays Vim's insert at the row's start; go-to-sub has no key.
    check(&[("  a|b", "gIx<Esc>", "|x  ab")]);
}

#[test]
fn folds() {
    use FoldCmd::*;
    let cases = [
        ("zo", Open { recursive: false }),
        ("zO", Open { recursive: true }),
        ("zv", Open { recursive: false }),
        ("zc", Close { recursive: false }),
        ("zC", Close { recursive: true }),
        ("za", Toggle { recursive: false }),
        ("zA", Toggle { recursive: true }),
        ("zR", OpenAll),
        ("zM", CloseAll),
    ];
    for (keys, fold) in cases {
        assert_eq!(effects("|ab", keys), vec![Effect::Fold(fold)], "{keys}");
    }
    // Manual folds are not made.
    for keys in ["zf", "zd", "zE", "zF"] {
        let mut r = Run::new("|ab");
        r.keys(keys);
        assert_eq!(r.effects, vec![Effect::Beep], "{keys}");
        assert_eq!(r.view.pending_keys(), "");
    }
}

#[test]
fn file_and_url_under_the_caret() {
    let file = |path: &str, line, column| Effect::OpenFile {
        path: path.to_string(),
        line,
        column,
    };
    assert_eq!(
        effects("see |src/main.rs here", "gf"),
        vec![file("src/main.rs", None, None)]
    );
    assert_eq!(
        effects("at sr|c/a.rs:12:5.", "gf"),
        vec![file("src/a.rs", Some(12), Some(5))]
    );
    assert_eq!(
        effects("|  ../b.rs:3, x", "gf"),
        vec![file("../b.rs", Some(3), None)]
    );
    assert_eq!(
        effects("|  ", "gf"),
        vec![Effect::Error("E446: No file name under cursor".into())]
    );
    let mut r = Run::new("|my file.rs:7 x");
    r.keys("vtxgf");
    assert_eq!(r.effects, vec![file("my file.rs", Some(7), None)]);
    assert_eq!(r.view.mode(), Mode::Normal);

    let url = |u: &str| vec![Effect::OpenUrl(u.to_string())];
    assert_eq!(
        effects("see |https://a.org/x.", "gx"),
        url("https://a.org/x")
    );
    assert_eq!(
        effects("(https://en.wikipedia.org/wiki/A_(b)|)", "gx"),
        url("https://en.wikipedia.org/wiki/A_(b)")
    );
    assert_eq!(effects("|go to www.a.org!", "gx"), url("https://www.a.org"));
    assert_eq!(effects("|nothing", "gx"), vec![Effect::Beep]);
    assert_eq!(
        effects("|www.a.org/x y", "vtygx"),
        url("https://www.a.org/x")
    );
}

#[test]
fn change_list() {
    check(&[
        ("|abc\nabc\nabc", "xjjxg;", "bc\nabc\n|bc"),
        ("|abc\nabc\nabc", "xjjxg;g;", "|bc\nabc\nbc"),
        ("|abc\nabc\nabc", "xjjx2g;", "|bc\nabc\nbc"),
        ("|abc\nabc\nabc", "xjjxg;g;g,", "bc\nabc\n|bc"),
        ("|abc\nabc\nabc", "xjjxk9g;", "|bc\nabc\nbc"),
        // A change on the row of the last, within textwidth: one entry.
        ("|abcdef", "xllx0g;", "bc|ef"),
        ("|a\nb", "ixy<Esc>jAz<Esc>g;g;", "x|ya\nbz"),
        // `'.` is the last change.
        ("|abc\nabc", "jx0k`.", "abc\n|bc"),
        ("|a\nb", "ixy<Esc>j`.", "x|ya\nb"),
        ("|a\nb", "ixy<Esc>j'.", "|xya\nb"),
    ]);
    let error = |before: &str, keys: &str, e: &str| {
        let mut r = Run::new(before);
        r.keys(keys);
        assert_eq!(r.effects.last(), Some(&Effect::Error(e.into())), "{keys}");
    };
    error("|a", "g;", "E664: Changelist is empty");
    error("|a", "g,", "E664: Changelist is empty");
    error(
        "|abc\nabc\nabc",
        "xjjxg;g;g;",
        "E662: At start of changelist",
    );
    error("|abc\nabc\nabc", "xjjxg;g,", "E663: At end of changelist");
    // An undo moves the last entry rather than adding one.
    let mut r = Run::new("|ab\ncd");
    r.keys("xjxug;g;");
    assert_eq!(r.shown(), "|b\ncd");
    r.keys("g;");
    assert_eq!(
        r.effects,
        vec![Effect::Error("E662: At start of changelist".into())]
    );
    // At most 100 entries.
    let text: String = (0..120).map(|_| "ab\n").collect();
    let mut r = Run::new(&format!("|{text}"));
    r.keys(&"xj".repeat(120));
    r.keys("200g;");
    assert_eq!(r.editor.cursor_point().row, 20);
}
