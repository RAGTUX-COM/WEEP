mod common;
use common::*;
use weep_vim::*;

#[test]
fn delete_change_yank() {
    check(&[
        ("|foo bar", "dw", "|bar"),
        ("foo |bar", "dw", "foo| "),
        ("foo |bar\nbaz", "dw", "foo| \nbaz"),
        ("foo |bar\n  baz", "dw", "foo| \n  baz"),
        ("|a b c", "d2w", "|c"),
        ("|a b c", "2dw", "|c"),
        ("|a b c d e", "2d2w", "|e"),
        ("|foo bar", "de", "| bar"),
        ("foo ba|r", "db", "foo |r"),
        ("a|bcd", "d$", "|a"),
        ("ab|cd", "d0", "|cd"),
        ("|a,b,c", "dt,", "|,b,c"),
        ("|a,b,c", "df,", "|b,c"),
        ("|a,b,c", "d2f,", "|c"),
        ("|a\nb\nc", "dj", "|c"),
        ("a\n|b\nc", "dk", "|c"),
        ("|a\nb\nc", "dG", "|"),
        ("a\nb\n|c", "dgg", "|"),
        ("|a\n  b\n\nc", "d}", "|\nc"),
        ("a|b\n  b\n\nc", "d}", "|a\n\nc"),
        ("|foo bar", "cwx<Esc>", "|x bar"),
        ("|foo  bar", "cwx<Esc>", "|x  bar"),
        ("fo|o bar", "cwx<Esc>", "fo|x bar"),
        ("|foo bar", "c2wx<Esc>", "|x"),
        ("|foo bar", "cex<Esc>", "|x bar"),
        ("a|bcd", "Cx<Esc>", "a|x"),
        ("a|bc", "sx<Esc>", "a|xc"),
        ("  a|b\nc", "Sx<Esc>", "  |x\nc"),
        ("  |ab\nc", "ccx<Esc>", "  |x\nc"),
        ("|a\nb\nc", "cjx<Esc>", "|x\nc"),
    ]);
}

#[test]
fn rows() {
    check(&[
        ("|foo bar", "dd", "|"),
        ("a\n|b\nc", "dd", "a\n|c"),
        ("a\nb\n|c", "dd", "a\n|b"),
        ("a\nb\n|c\n", "dd", "a\n|b\n"),
        ("a\n|b\nc\n", "2dd", "|a\n"),
        ("a\n|  b\n  c", "dd", "a\n  |c"),
        ("|a\nb\nc", "5dd", "|"),
        ("|a\nb", "yyp", "a\n|a\nb"),
        ("|a\nb", "yyP", "|a\na\nb"),
        ("a\n|b", "yyp", "a\nb\n|b"),
        ("|a\nb", "ddp", "b\n|a"),
        ("|a\nb", "Yp", "a\n|a\nb"),
        ("|a\nb", "yj2p", "a\n|a\nb\na\nb\nb"),
        ("|a\nb\nc", "yjGp", "a\nb\nc\n|a\nb"),
    ]);
}

#[test]
fn chars_and_puts() {
    check(&[
        ("a|bc", "x", "a|c"),
        ("ab|c", "x", "a|b"),
        ("a|bc", "X", "|bc"),
        ("a|bcd", "2x", "a|d"),
        ("a|bcd", "5x", "|a"),
        ("a|bcd", "D", "|a"),
        ("a|bc", "<Del>", "a|c"),
        ("|foo bar", "yiwP", "fo|ofoo bar"),
        ("|foo bar", "yiw$p", "foo barfo|o"),
        ("|ab", "xp", "b|a"),
        ("|a", "yl3p", "aaa|a"),
        ("|ab", "ylgpx", "a|a"),
        ("|ab", "ylgP", "a|ab"),
        ("|", "p", "|"),
    ]);
}

#[test]
fn text_objects() {
    check(&[
        ("f(a, |b)", "di(", "f(|)"),
        ("f(a, |b)", "dib", "f(|)"),
        ("f(a, |b)", "da(", "|f"),
        ("f(a, (|b))", "d2i(", "f(|)"),
        ("x[|1, 2]", "ci[0<Esc>", "x[|0]"),
        ("{ |a }", "di{", "{|}"),
        ("fn f() {\n    |a;\n    b;\n}", "di{", "fn f() {\n|}"),
        ("fn f() {\n    |a;\n}", "ci{x<Esc>", "fn f() {\n    |x\n}"),
        ("x = \"a |b\"", "ci\"z<Esc>", "x = \"|z\""),
        ("x = \"a |b\" + 1", "da\"", "x = |+ 1"),
        ("x = 'a|b'", "di'", "x = '|'"),
        ("foo |bar baz", "diw", "foo | baz"),
        ("foo |bar baz", "daw", "foo |baz"),
        ("foo |bar", "daw", "fo|o"),
        ("foo |bar.baz qux", "diW", "foo | qux"),
        ("<a>|x</a>", "dit", "<a>|</a>"),
        ("<a><b>|x</b></a>", "d2it", "<a>|</a>"),
        ("<a>|x</a>", "dat", "|"),
        ("|a\nb\n\nc", "dap", "|c"),
        ("|a\nb\n\nc", "dip", "|\nc"),
        ("One. |Two. Three.", "dis", "One. | Three."),
        ("One. |Two. Three.", "das", "One. |Three."),
        ("a <|b> c", "di<", "a <|> c"),
        ("f(a, |b)", "yi(P", "f(a, |ba, b)"),
    ]);
}

#[test]
fn case_shift_join_replace() {
    check(&[
        ("|foo bar", "gUiw", "|FOO bar"),
        ("|Foo", "g~~", "|fOO"),
        ("|Foo", "g~g~", "|fOO"),
        ("|FOO bar", "guu", "|foo bar"),
        ("|abc", "gUU", "|ABC"),
        ("|abc", "gUgU", "|ABC"),
        ("|abc", "g??", "|nop"),
        ("|abc", "g?iw", "|nop"),
        ("|aBc", "~", "A|Bc"),
        ("|abc", "3~", "AB|C"),
        ("|abc", "10~", "AB|C"),
        ("|a\nb", ">>", "    |a\nb"),
        ("|a\nb", "2>>", "    |a\n    b"),
        ("|a\nb", ">j", "    |a\n    b"),
        ("    |a", "<<", "|a"),
        ("  |a", "<<", "|a"),
        ("|a\n\nb", ">2j", "    |a\n\n    b"),
        ("|a\nb\nc\nd", "3J", "a b| c\nd"),
        ("|a\nb\nc\nd", "J", "a| b\nc\nd"),
        ("|a\n  b", "J", "a| b"),
        ("|a\n)", "J", "a|)"),
        ("|a \nb", "J", "a |b"),
        ("|a\nb", "gJ", "a|b"),
        ("|a\n  b", "gJ", "a|  b"),
        ("|a\n  b\n  c", "3gJ", "a  b|  c"),
        ("a\n|b", "J", "a\n|b"),
        ("|abc", "rx", "|xbc"),
        ("|abc", "3rx", "xx|x"),
        ("|ab", "3rx", "|ab"),
        ("a|bc", "r<CR>", "a\n|c"),
    ]);
}

#[test]
fn numbers() {
    check(&[
        ("x |9 y", "<C-a>", "x 1|0 y"),
        ("|x 9", "5<C-x>", "x |4"),
        ("|x 1", "<C-x><C-x>", "x -|1"),
        ("|x -1", "2<C-a>", "x |1"),
        ("|0x0f", "<C-a>", "0x1|0"),
        ("|0xFF", "<C-a>", "0x10|0"),
        ("|a 1 2", "w<C-a>w<C-a>", "a 2 |3"),
        ("|9", "<C-a>.", "1|1"),
        ("|9", "<C-a>3.", "1|3"),
        ("|abc", "<C-a>", "|abc"),
    ]);
}

#[test]
fn undo_redo_line_undo() {
    check(&[
        ("|foo bar", "dwu", "|foo bar"),
        ("|a", "ix<Esc>u", "|a"),
        ("|a", "ixyz<Esc>u", "|a"),
        ("|foo bar", "dwu<C-r>", "|bar"),
        ("|foo bar", "cwx<Esc>u", "|foo bar"),
        ("|a b c", "dwdwuu", "|a b c"),
        ("|a b c", "dwdw2u", "|a b c"),
        ("|abc", "xxU", "|abc"),
        ("|abc", "xxUU", "|c"),
        ("|a\nb", "2ox<Esc>u", "|a\nb"),
        ("|a\nb", ":s/a/x/<CR>u", "|a\nb"),
    ]);
}

#[test]
fn registers() {
    check(&[
        ("|foo bar", "\"ayiww\"Ayiw$\"ap", "foo barfooba|r"),
        ("|a b", "yiww\"_dwP", "a|a "),
        ("|a\nb", "dddd\"2p", "\n|a"),
        ("|a\nb", "dd\"1p", "b\n|a"),
        ("|ab cd", "yiwwdiw\"0P", "aba|b "),
        ("|ab cd", "xw\"-P", "b |acd"),
        ("|a", "ix<Esc>\".p", "x|xa"),
        ("|a", ":s/a/b/<CR>\":p", "bs/a/b|/"),
        ("|abc", "/b<CR>\"/P", "a|bbc"),
        ("|x", "\"%P", "/w/main.r|sx"),
    ]);
}

#[test]
fn dot_repeats() {
    check(&[
        ("|a b c", "dw.", "|c"),
        ("|a\nb\nc", "dd.", "|c"),
        ("|abc abc", "cwx<Esc>w.", "x |x"),
        ("|a\nb", "Ax<Esc>j.", "ax\nb|x"),
        ("|abcdef", "2x3.", "|f"),
        ("|abcdef", "2x.", "|ef"),
        ("|a\nb\nc", "A;<Esc>j.j.", "a;\nb;\nc|;"),
        ("|x", "3ia<Esc>", "aa|ax"),
        ("|x", "ia<Esc>3.", "aa|aax"),
        ("|a\nb\nc\nd", "J.", "a b| c\nd"),
        ("|a b", ">>.", "        |a b"),
        ("|aaaa", "rx.", "|xaaa"),
        ("|aaaa", "rxl.", "x|xaa"),
        ("|abc", "~.", "AB|c"),
        ("|ab ab", "gUiww.", "AB |AB"),
        ("|abcdef", "vlxl.", "c|f"),
        ("|a\nb\nc\nd\ne", "Vjd.", "|e"),
        ("|a a a", ":s/a/b/<CR>&", "|b b a"),
        ("|x\ny", "ofoo<Esc>j.", "x\nfoo\ny\nfo|o"),
        ("|a,b,c", "dt,.", "|,c"),
        ("|a,b,c", "df,.", "|c"),
        ("|foo foo", "/foo<CR>N", "|foo foo"),
    ]);
}

#[test]
fn macros() {
    check(&[
        ("|a\nb\nc", "qaA!<Esc>jq2@a", "a!\nb!\nc|!"),
        ("|a\nb\nc", "qaA!<Esc>jq@a@@", "a!\nb!\nc|!"),
        ("|1\n2\n3", "qq<C-a>jq5@q", "2\n3\n|4"),
        ("|a b c d", "qwdwq2@w", "|d"),
        ("|a\nb", "qaxjq:2<CR>@a", "|\n"),
        ("|x x x", "qa:s/x/y/<CR>q@:", "|y y x"),
    ]);
    let mut r = Run::new("|a");
    r.keys("qa");
    assert_eq!(r.vim.recording(), Some('A'));
    r.keys("ix<Esc>q");
    assert_eq!(r.vim.recording(), None);
    assert_eq!(r.vim.registers.get('a').unwrap().text, "ix\x1b");
    // `qA` appends to the macro in `a`.
    r.keys("qAxq");
    assert_eq!(r.vim.registers.get('a').unwrap().text, "ix\x1bx");
    let mut r = Run::new("|abcd");
    r.keys("qaxqqAxq@a");
    assert_eq!(r.shown(), "|");
    // A macro is a register's text: yanked, edited, run.
    let mut r = Run::new("|x\nabc");
    r.keys("\"ay$j@a");
    assert_eq!(r.shown(), "x\n|bc");
}

#[test]
fn operators_over_row_ends() {
    // `whichwrap` with `l`: at a row's last char an operator takes that
    // char, then the line break; with `h` (and `b`, Backspace) one left
    // of a row's start takes the break before it.
    let wrap = |ww: &str, cases: &[(&str, &str, &str)]| {
        for (before, keys, after) in cases {
            let mut run = Run::new(before);
            run.vim.options.whichwrap = ww.to_string();
            run.keys(keys);
            assert_eq!(run.shown(), *after, "{ww:?}: {before:?} + {keys:?}");
        }
    };
    wrap(
        "b,s,h,l",
        &[
            ("a|b\ncd", "dl", "|a\ncd"),
            ("a|b\ncd", "x", "|a\ncd"),
            ("a|b\ncd", "3x", "a|d"),
            ("ab\n|cd", "X", "ab|cd"),
            ("ab\n|cd", "dh", "ab|cd"),
            ("ab\nc|d", "3dh", "a|d"),
            ("ab\n|cd", "d<BS>", "ab|cd"),
            ("a|b\ncd", "d<Space>", "|a\ncd"),
            ("a|b\ncd", "2d<Space>", "|a\ncd"),
        ],
    );
    check(&[
        ("ab\n|cd", "X", "ab\n|cd"),
        ("a|b\ncd", "3x", "|a\ncd"),
        ("ab\n|cd", "d<BS>", "ab|cd"),
    ]);
}

#[test]
fn argument_indent_and_entire_objects() {
    check(&[
        ("f(a, |b, c)", "dia", "f(a, |, c)"),
        ("f(a, |b, c)", "daa", "f(a, |c)"),
        ("f(|a, b, c)", "daa", "f(|b, c)"),
        ("f(a, b, |c)", "daa", "f(a, b|)"),
        ("f(|a)", "daa", "f(|)"),
        ("f(|a)", "cia1<Esc>", "f(|1)"),
        ("f(a, g(|x, y), z)", "daa", "f(a, g(|y), z)"),
        ("f(a, g(|x, y), z)", "d2aa", "f(a, |z)"),
        ("f(\n    a,\n    |b,\n)", "daa", "f(\n    a,\n    |)"),
        ("|x", "dia", "|x"),
        ("x\n  |a\n\n  b\ny", "dii", "x\n|y"),
        ("x\n  |a\n  b\ny", "dai", "|y"),
        ("x\n  |a\n  b\ny\nz", "daI", "|z"),
        ("x\n  |a\n  b\ny", "yiiP", "x\n  |a\n  b\n  a\n  b\ny"),
        ("a\n|b", "dae", "|"),
        ("\na\n|b\n\n", "die", "\n|\n"),
    ]);
}

#[test]
fn search_match_objects() {
    check(&[
        ("|x foo y foo", "/foo<CR>0dgn", "x | y foo"),
        ("x foo |y", "?foo<CR>ldgn", "x | y"),
        ("|x foo y foo", "/foo<CR>0cgnbar<Esc>", "x ba|r y foo"),
        ("|x foo y foo", "/foo<CR>0cgnbar<Esc>.", "x bar y ba|r"),
        ("|x foo y foo z", "/foo<CR>$dgN", "x foo y | z"),
        ("|a x x x", "/x<CR>0d2gn", "a x | x"),
        ("|x foo y foo", "/foo<CR>0dgnu", "|x foo y foo"),
    ]);
    let mut r = Run::new("|ab");
    r.keys("/b<CR>xgn");
    assert_eq!(
        r.effects,
        vec![Effect::Error("E486: Pattern not found: b".into())]
    );
    let mut r = Run::new("|ab");
    r.keys("dgn");
    assert_eq!(
        r.effects,
        vec![Effect::Error("E35: No previous regular expression".into())]
    );
}

/// `gU`, `gu` and `g~` as Vim 9.2 and Neovim 0.12 do them: a char for a
/// char, so what Unicode writes as several stays (`ß` has a capital).
#[test]
fn a_case_is_one_char_for_one() {
    for (text, upper, lower, toggled) in [
        ("straße", "STRAẞE", "straße", "STRAẞE"),
        ("STRAẞE", "STRAẞE", "straße", "straße"),
        ("ﬁn ŉ", "ﬁN ŉ", "ﬁn ŉ", "ﬁN ŉ"),
        ("İı", "İI", "iı", "iI"),
        ("ᾳᾀᾼ", "ᾼᾈᾼ", "ᾳᾀᾳ", "ᾼᾈᾳ"),
        ("ÿΣ", "ŸΣ", "ÿσ", "Ÿσ"),
    ] {
        for (keys, want) in [("gUU", upper), ("guu", lower), ("g~~", toggled)] {
            let mut run = Run::new(&format!("|{text}"));
            run.keys(keys);
            assert_eq!(run.editor.buffer.text(), want, "{text} {keys}");
        }
    }
    // `:s` has no capital for `ß`.
    let mut run = Run::new("|straße ﬁ");
    run.keys(":s/.*/\\U&/<cr>");
    assert_eq!(run.editor.buffer.text(), "STRAßE ﬁ");
}

/// Several carets whose commands reach the same text do it once.
#[test]
fn carets_that_share_text_change_it_once() {
    for (text, keys, want) in [
        ("ab c|d|e| fg\n", "i<C-w><esc>", "ab  fg\n"),
        ("ab c|d|e fg\n", "i<C-u><esc>", "e fg\n"),
        ("|a| b|\nc\n", ">>", "    a b\nc\n"),
        ("    |a| b|\nc\n", "<<", "a b\nc\n"),
        ("|a|\nb\nc\n", ">j", "    a\n    b\nc\n"),
        ("|a  b| c\n", "gqq", "a b c\n"),
        ("|a  b| c\nd\n|e\nf\n", "gqj", "a b c d\ne f\n"),
        ("|a  b| c\n", "Vrx", "xxxxxx\n"),
        ("|1 b| 2\n", "V<C-a>", "2 b 2\n"),
    ] {
        let mut run = Run::new(text);
        let before = run.editor.buffer.text();
        run.keys(keys);
        assert_eq!(run.editor.buffer.text(), want, "{text:?} {keys}");
        run.keys("u");
        assert_eq!(run.editor.buffer.text(), before, "{text:?} {keys}u");
    }
}
