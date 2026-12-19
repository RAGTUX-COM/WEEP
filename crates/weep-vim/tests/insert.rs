mod common;
use common::*;
use weep_vim::*;

#[test]
fn entering_and_typing() {
    check(&[
        ("a|bc", "ix<Esc>", "a|xbc"),
        ("a|bc", "ax<Esc>", "ab|xc"),
        ("a|", "ax<Esc>", "a|x"),
        ("|", "ax<Esc>", "|x"),
        ("  a|bc", "Ix<Esc>", "  |xabc"),
        ("  a|bc", "gIx<Esc>", "|x  abc"),
        ("a|bc", "Ax<Esc>", "abc|x"),
        ("  |a\nb", "ox<Esc>", "  a\n  |x\nb"),
        ("  |a\nb", "Ox<Esc>", "  |x\n  a\nb"),
        ("|a", "ox<CR>y<Esc>", "a\nx\n|y"),
        ("|a", "ix<BS>y<Esc>", "|ya"),
        ("|a", "i<Tab><Esc>", "   | a"),
        ("|a", "i<Del><Esc>", "|"),
        ("a|b", "ix<Left>y<Esc>", "a|yxb"),
        ("|ab", "i<End>x<Esc>", "ab|x"),
        ("a|b", "a<Home>x<Esc>", "|xab"),
        ("|a\nb", "i<Down>x<Esc>", "a\n|xb"),
        // Vim has no row after a final line break: Down stops at the last
        // row, Up at the first, each caret staying where it was.
        ("a\n|b\n", "i<Down>x<Esc>", "a\n|xb\n"),
        ("|a\nb\n", "i<Down><Down><Down>x<Esc>", "a\n|xb\n"),
        ("a|b\nc", "i<Up>x<Esc>", "a|xb\nc"),
        ("|a\nb\n", "i<PageDown>x<Esc>", "a\n|xb\n"),
        // A text without a final line break: a line left empty at its end
        // is a line, as in Vim, so a second line break keeps it.
        ("|a", "A<CR><Esc>", "a\n|\n"),
        ("|a", "o<Esc>", "a\n|\n"),
        ("|a", "A<CR><CR><Esc>", "a\n\n|\n"),
        ("|a", "A<CR>b<Esc>", "a\n|b"),
        ("|", "o<Esc>", "\n|\n"),
        ("|a", "o<Esc>u", "|a"),
        ("|a", "o<Esc>u<C-r>", "a\n|\n"),
        ("|a", "A<CR><Up><Down>x<Esc>", "a\n|x"),
        ("|a", "A<CR><Down>x<Esc>", "a\n|x"),
        ("|a\nb", "jcc<Esc>", "a\n|\n"),
        ("|a\n", "o<Esc>", "a\n|\n"),
        ("|ab", "ax<Esc>gix<Esc>", "ax|xb"),
        ("|x", "3ia<Esc>", "aa|ax"),
        ("|x", "2ab<Esc>", "xb|b"),
        ("|x", "3Ab<Esc>", "xbb|b"),
        ("|x", "2oy<Esc>", "x\ny\n|y"),
        ("|x", "2Oy<Esc>", "y\n|y\nx"),
        ("|x", "2ia<CR><Esc>", "a\na\n|x"),
    ]);
}

#[test]
fn insert_chords() {
    check(&[
        ("|", "ifoo bar<C-w>x<Esc>", "foo |x"),
        ("|", "ifoo<C-w>bar<Esc>", "ba|r"),
        ("  ab|c", "a<C-u>x<Esc>", "  |x"),
        ("  |abc", "i<C-u>x<Esc>", "|xabc"),
        ("a\n|b", "i<C-w><Esc>", "|ab"),
        ("|abc", "A<C-o>0x<Esc>", "|xabc"),
        ("|a b", "A<C-o>dbx<Esc>", "a |x"),
        ("|foo", "yiwA <C-r>\"<Esc>", "foo fo|o"),
        ("a|b", "i<C-t><Esc>", "    |ab"),
        ("    a|b", "i<C-d><Esc>", "|ab"),
        ("abc\n|", "i<C-y><C-y><Esc>", "abc\na|b"),
        ("|\nabc", "i<C-e><Esc>", "|a\nabc"),
        ("|a", "ix<Esc>A<C-a><Esc>", "xa|x"),
        ("|a", "i<C-v><Esc>", "|a"),
    ]);
}

#[test]
fn replace_mode() {
    check(&[
        ("|abc", "Rxy<Esc>", "x|yc"),
        ("|abc", "Rxy<BS><BS><Esc>", "|abc"),
        ("|ab", "Rxyz<Esc>", "xy|z"),
        ("|ab", "Rxyz<BS><Esc>", "x|y"),
        ("|abcdef", "2Rxy<Esc>", "xyx|yef"),
        ("|abc", "Rx<Esc>l.", "x|xc"),
        ("|ab\ncd", "Rx<CR>y<Esc>", "x\n|y\ncd"),
        ("|abc", "ix<Insert>y<Esc>", "x|ybc"),
    ]);
    let mut r = Run::new("|abc");
    r.keys("R");
    assert_eq!(r.view.mode_name(), "REPLACE");
    assert_eq!(r.view.caret_shape(), CaretShape::Underline);
}

#[test]
fn modes_and_carets() {
    let mut r = Run::new("|abc");
    assert_eq!(r.view.mode_name(), "NORMAL");
    assert_eq!(r.view.caret_shape(), CaretShape::Block);
    r.keys("i");
    assert_eq!(
        (r.view.mode_name(), r.view.caret_shape()),
        ("INSERT", CaretShape::Bar)
    );
    r.keys("<C-o>");
    assert_eq!(r.view.mode_name(), "(INSERT)");
    r.keys("<Esc>");
    assert_eq!(r.view.mode_name(), "INSERT");
    r.keys("<C-r>");
    assert_eq!(r.view.pending_keys(), "^R");
    r.keys("<Esc><Esc>v");
    assert_eq!(r.view.mode_name(), "VISUAL");
    r.keys("V");
    assert_eq!(r.view.mode_name(), "V-LINE");
    r.keys("<C-v>");
    assert_eq!(r.view.mode_name(), "V-BLOCK");
    r.keys("<Esc>r");
    assert_eq!(r.view.caret_shape(), CaretShape::Underline);
    assert_eq!(r.view.pending_keys(), "r");
    r.keys("<Esc>\"a3d");
    assert_eq!(r.view.pending_keys(), "\"a3d");
    assert_eq!(r.view.caret_shape(), CaretShape::Block);
    r.keys("<Esc><C-w>");
    assert_eq!(r.view.pending_keys(), "^W");
    r.keys("<Esc>:");
    assert_eq!(r.view.mode_name(), "COMMAND");
    r.keys("s/a");
    let line = r.view.command_line().unwrap();
    assert_eq!(
        (line.prefix, line.text.as_str(), line.caret),
        (':', "s/a", 3)
    );
}

#[test]
fn completion_chords_ask_the_app() {
    // Ctrl+N and Ctrl+P open the app's completion (or move in it), the
    // text untouched; `.` leaves them out.
    let mut r = Run::new("|a");
    r.keys("i<C-n>");
    assert!(r.consumed);
    assert_eq!(r.effects, vec![Effect::Complete { forward: true }]);
    r.keys("<C-p>");
    assert!(r.consumed);
    assert_eq!(r.effects, vec![Effect::Complete { forward: false }]);
    assert_eq!(r.shown(), "|a");
    r.keys("x");
    assert!(r.consumed);
    r.keys("<Esc>.");
    assert_eq!(r.shown(), "|xxa");
    let mut r = Run::new("|ab");
    r.keys("R<C-n>x<Esc>");
    assert_eq!(r.shown(), "|xb");
    assert!(ENGINE_CTRL_CHORDS.contains(&'n') && ENGINE_CTRL_CHORDS.contains(&'p'));
}

#[test]
fn auto_pairs_follow_the_context() {
    let mut vim = Vim::new();
    let mut view = VimView::new();
    let mut e = editor("|");
    let ctx = Context {
        auto_pairs: true,
        indenter: true,
        ..Default::default()
    };
    vim.feed_keys(&mut view, &mut e, &ctx, &parse_keys("if(x<Esc>"));
    assert_eq!(e.text(), "f(x)");
    let mut e = editor("|fn f() {");
    vim.feed_keys(&mut view, &mut e, &ctx, &parse_keys("ox<Esc>"));
    assert_eq!(e.text(), "fn f() {\n    x");
}

#[test]
fn arrows_over_row_ends() {
    // Insert mode's arrows stop at a row's ends unless `whichwrap` has
    // `[` (left) or `]` (right).
    check(&[
        ("ab\n|cd", "i<Left>x<Esc>", "ab\n|xcd"),
        ("a|b\ncd", "a<Right>x<Esc>", "ab|x\ncd"),
        ("a|b", "i<Left><Left>x<Esc>", "|xab"),
    ]);
    for (before, keys, after) in [
        ("ab\n|cd", "i<Left>x<Esc>", "ab|x\ncd"),
        ("a|b\ncd", "a<Right>x<Esc>", "ab\n|xcd"),
        ("|a\n|b", "A<Right>x<Esc>", "a\n|xb|x"),
    ] {
        let mut r = Run::new(before);
        r.vim.options.whichwrap = "b,s,[,]".into();
        r.keys(keys);
        assert_eq!(r.shown(), after, "{before:?} + {keys:?}");
    }
}
