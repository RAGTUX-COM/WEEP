//! IdeaVim's emulated plugins, on by default: tpope's surround and
//! commentary, highlightedyank.

mod common;
use common::*;
use weep_vim::*;

/// Each case with the options `set` changes, on a fresh engine.
fn check_with(set: fn(&mut Options), cases: &[(&str, &str, &str)]) {
    let mut failures = Vec::new();
    for (before, keys, after) in cases {
        let mut run = Run::new(before);
        set(&mut run.vim.options);
        run.keys(keys);
        if run.shown() != *after {
            failures.push(format!(
                "{before:?} + {keys:?}: expected {after:?}, got {:?}",
                run.shown()
            ));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// Keys with the comment marks given (the harness has `//` and `/* */`).
fn with_marks(
    before: &str,
    keys: &str,
    line: Option<&str>,
    block: Option<(&str, &str)>,
) -> (String, Vec<Effect>) {
    let mut vim = Vim::new();
    let mut view = VimView::new();
    let mut e = editor(before);
    let ctx = Context {
        line_comment: line,
        block_comment: block,
        ..Default::default()
    };
    let o = vim.feed_keys(&mut view, &mut e, &ctx, &parse_keys(keys));
    (marked(&e, &view), o.effects)
}

#[test]
fn surround_adds() {
    check(&[
        ("hello |world", "ysiw)", "hello |(world)"),
        ("hello |world", "ysiwb", "hello |(world)"),
        ("hello |world", "ysiw(", "hello |( world )"),
        ("hello |world", "ysiw}", "hello |{world}"),
        ("hello |world", "ysiw{", "hello |{ world }"),
        ("hello |world", "ysiwr", "hello |[world]"),
        ("hello |world", "ysiwa", "hello |<world>"),
        ("hello |world", "ysiw\"", "hello |\"world\""),
        ("hello |world", "ysiw*", "hello |*world*"),
        // White space ending a motion's text stays outside.
        ("|hello world", "ysaw]", "|[hello] world"),
        ("|hello world", "ys2w'", "|'hello world'"),
        ("|hello world", "ys2aw'", "|'hello world'"),
        ("  |foo bar  ", "yss)", "  |(foo bar)  "),
        ("|a\nb\nc", "2yss)", "|(a\nb)\nc"),
        ("|a\nb", "ysj)", "|(\na\nb\n)"),
        ("  |a\n  b", "ysip}", "  |{\n  a\n  b\n  }"),
        ("|foo", "ysiwtem<CR>", "|<em>foo</em>"),
        ("|foo", "ysiw<em><CR>", "|<em>foo</em>"),
        ("|foo", "ysiwt<a href=\"x\"><CR>", "|<a href=\"x\">foo</a>"),
        ("|foo", "ysiwtbr/<CR>", "|<br />foo"),
        ("|foo", "ysiwte<BS>b<CR>", "|<b>foo</b>"),
        ("|foo", "ysiwx", "|foo"),
        ("|foo", "ysiwt<CR>", "|foo"),
        // On rows of their own, the text one level in.
        ("|foo", "ySiw}", "|{\n    foo\n}"),
        ("  |foo", "ySS}", "  |{\n      foo\n  }"),
        ("|a\nb", "ySj)", "|(\n    a\n    b\n)"),
        ("|a b\n|c d", "ysiw)", "|(a) b\n|(c) d"),
        ("|a b", "ysiw)u", "|a b"),
        ("|a b", "ysiw)W.", "(a) |(b)"),
        ("|a\nb", "yss)j.", "(a)\n|(b)"),
    ]);
}

#[test]
fn surround_deletes_and_changes() {
    check(&[
        ("f(|a b)", "ds(", "f|a b"),
        ("f(|a b)", "dsb", "f|a b"),
        ("( |a )", "ds(", "|a"),
        ("( |a )", "ds)", "| a "),
        ("[|a]", "ds]", "|a"),
        ("{|a}", "dsB", "|a"),
        ("<|a>", "ds>", "|a"),
        ("x \"|a\" y", "ds\"", "x |a y"),
        ("'|a'", "ds'", "|a"),
        ("<b>|x</b>", "dst", "|x"),
        ("*a|b*", "ds*", "|ab"),
        ("((|a))", "2ds)", "|(a)"),
        ("|a", "ds(", "|a"),
        ("(|a) (b)", "ds(f(.", "a |b"),
        ("(|a)", "cs)]", "|[a]"),
        ("(|a)", "cs)[", "|[ a ]"),
        ("( |a )", "cs(]", "|[a]"),
        ("( |a )", "cs)]", "|[ a ]"),
        ("'|a'", "cs'\"", "|\"a\""),
        ("\"|a\"", "cs\"t", "\"|a\""),
        ("\"|a\"", "cs\"tp<CR>", "|<p>a</p>"),
        (
            "<div class=\"x\">|a</div>",
            "csttp<CR>",
            "|<p class=\"x\">a</p>",
        ),
        ("<div class=\"x\">|a</div>", "cst<p><CR>", "|<p>a</p>"),
        ("x = (|a)", "cS){", "x = |{\n    a\n}"),
        ("(|a) (b)", "cs)]f(.", "[a] |[b]"),
        ("(|a)\n(|b)", "cs)]", "|[a]\n|[b]"),
        ("(|a)", "cs)]u", "(|a)"),
    ]);
}

#[test]
fn surround_in_visual_mode() {
    check(&[
        ("|ab cd", "veS)", "|(ab) cd"),
        ("|ab cd", "veS(", "|( ab ) cd"),
        ("|ab cd", "veStem<CR>", "|<em>ab</em> cd"),
        ("|a\nb", "VjS}", "|{\na\nb\n}"),
        ("  |a\nb", "VS]", "  |[\n  a\n  ]\nb"),
        ("|ab\ncd", "<C-v>jS'", "|'a'b\n'c'd"),
        ("|ab", "vlSx", "a|b"),
    ]);
}

#[test]
fn surround_tag_prompt() {
    let mut r = Run::new("|foo");
    r.keys("ysiwtem");
    assert_eq!(r.view.pending_keys(), "ysiwtem");
    assert_eq!(r.text(), "foo");
    r.keys("<BS>");
    assert_eq!(r.view.pending_keys(), "ysiwte");
    r.keys("<BS>");
    assert_eq!(r.view.pending_keys(), "ysiwt");
    // Backspace with no tag typed drops the command.
    r.keys("<BS>");
    assert_eq!(r.view.pending_keys(), "");
    assert_eq!(r.effects, vec![Effect::Beep]);
    r.keys("ysiwtem<Esc>");
    assert_eq!(r.view.pending_keys(), "");
    assert_eq!(r.shown(), "|foo");
}

#[test]
fn surround_off_is_plain_vim() {
    check_with(
        |o| o.surround = false,
        &[("|a\nb\nc", "VjSx<Esc>", "|x\nc"), ("|ab", "ys", "|ab")],
    );
    for keys in ["ys", "ds", "cs"] {
        let mut r = Run::new("(|a)");
        r.vim.options.surround = false;
        r.keys(keys);
        assert_eq!(r.effects, vec![Effect::Beep], "{keys}");
        assert_eq!(r.view.pending_keys(), "");
    }
}

#[test]
fn commentary() {
    check(&[
        ("|a\nb", "gcc", "|// a\nb"),
        ("|// a\nb", "gcc", "|a\nb"),
        ("|//a\nb", "gcc", "|a\nb"),
        ("  |a\n    b\n\nc", "gcj", "|  // a\n  //   b\n\nc"),
        ("|  // a\n  //   b", "gcj", "|  a\n    b"),
        ("|a\n\nb", "gc2j", "|// a\n\n// b"),
        ("|// a\nb", "gcj", "|// // a\n// b"),
        ("|a\nb\nc", "2gcc", "|// a\n// b\nc"),
        ("|a\nb\nc", "gcip", "|// a\n// b\n// c"),
        ("a|b\nc", "Vjgc", "|// ab\n// c"),
        ("|a\nb", "gccj.", "// a\n|// b"),
        ("|a\nb", "gcc.", "|a\nb"),
        ("|a\nb", "gcju", "|a\nb"),
        ("|a\n|b", "gcc", "|// a\n|// b"),
        ("|a\n\nb", "gcc", "|// a\n\nb"),
        ("|\na", "gcc", "|\na"),
        // `gc` after an operator: the comment block, blank rows inside it.
        ("x\n|// a\n// b\ny", "dgc", "x\n|y"),
        ("x\n// a\n|// b\n\n// c\ny", "dgc", "x\n|y"),
        ("x\n// a\n|// b\n\ny", "cgcz<Esc>", "x\n|z\n\ny"),
        ("x\n// a\n|// b\ny", "gcgc", "x\n|a\nb\ny"),
        ("|x\n// a", "dgc", "|x\n// a"),
    ]);
    check_with(|o| o.commentary = false, &[("|a\nb", "gcc", "|a\nb")]);
    let mut r = Run::new("|a");
    r.vim.options.commentary = false;
    r.keys("gc");
    assert_eq!(r.effects, vec![Effect::Beep]);
}

#[test]
fn commentary_marks_of_the_language() {
    assert_eq!(
        with_marks("|  a\n  b", "gcj", None, Some(("/*", "*/"))).0,
        "|  /* a */\n  /* b */"
    );
    assert_eq!(
        with_marks("|  /* a */\n  /*b*/", "gcj", None, Some(("/*", "*/"))).0,
        "|  a\n  b"
    );
    assert_eq!(with_marks("|a", "gcc", Some("#"), None).0, "|# a");
    let (shown, effects) = with_marks("|a", "gcc", None, None);
    assert_eq!(shown, "|a");
    assert_eq!(effects, vec![Effect::Beep]);
}

#[test]
fn highlighted_yank() {
    let yanked = |before: &str, keys: &str| {
        let mut r = Run::new(before);
        r.keys(keys);
        r.effects
            .iter()
            .filter_map(|e| match e {
                Effect::Yanked(r) => Some(r.clone()),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(yanked("|ab cd", "yiw"), vec![vec![0..2]]);
    assert_eq!(yanked("a|b\ncd", "yy"), vec![vec![0..2]]);
    assert_eq!(yanked("a|b\ncd", "Y"), vec![vec![0..2]]);
    assert_eq!(yanked("|ab\ncd\nef", "yj"), vec![vec![0..5]]);
    assert_eq!(yanked("|ab\n|cd", "yy"), vec![vec![0..2, 3..5]]);
    assert_eq!(yanked("|abc", "vly"), vec![vec![0..2]]);
    assert_eq!(yanked("|abc\ndef", "<C-v>jly"), vec![vec![0..2, 4..6]]);
    assert_eq!(
        yanked("|ab", "ysiw)"),
        Vec::<Vec<std::ops::Range<usize>>>::new()
    );
    assert_eq!(
        yanked("|ab", "dd"),
        Vec::<Vec<std::ops::Range<usize>>>::new()
    );
    let mut r = Run::new("|ab");
    r.vim.options.highlightedyank = false;
    r.keys("yy");
    assert!(r.effects.is_empty());
}
