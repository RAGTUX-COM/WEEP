mod common;
use common::*;
use weep_vim::*;

#[test]
fn substitute() {
    check(&[
        ("|foo foo", ":s/foo/bar/<CR>", "|bar foo"),
        ("|foo foo", ":s/foo/bar/g<CR>", "|bar bar"),
        ("|a\na", ":%s/a/b/g<CR>", "b\n|b"),
        ("|ab", ":s/\\(a\\)\\(b\\)/\\2\\1/<CR>", "|ba"),
        ("|ab", ":s/a/[&]/<CR>", "|[a]b"),
        ("|a b", ":s/ /\\r/<CR>", "a\n|b"),
        ("|foo", ":s/foo/\\u&/<CR>", "|Foo"),
        ("|foo bar", ":s/\\w\\+/\\U&/g<CR>", "|FOO BAR"),
        ("|a,b", ":s#,#;#<CR>", "|a;b"),
        ("|a/b", ":s/\\//-/<CR>", "|a-b"),
        ("|x\n  a\nb", ":%s/^/# /<CR>", "# x\n#   a\n|# b"),
        ("|a\na\na", ":2,3s/a/b/<CR>", "a\nb\n|b"),
        ("|a a\na a", ":s/a/b/<CR>j:s<CR>", "b a\n|b a"),
        ("|a a\na a", ":s/a/b/g<CR>j:&&<CR>", "b b\n|b b"),
        ("|a a\na a", ":s/a/b/g<CR>j&", "b b\n|b a"),
        ("|a a\na a", ":s/a/b/g<CR>g&", "b b\n|b b"),
        ("|a\nb", ":s/x/y/<CR>", "|a\nb"),
        ("|aaa", ":s/a/b/g2<CR>", "|bbb"),
        ("|a\na\na", ":s/a/b/ 2<CR>", "b\n|b\na"),
        ("|Abc", ":s/abc/x/i<CR>", "|x"),
        ("|abc", "/b<CR>:s//x/<CR>", "|axc"),
        ("|a b a", ":s/a/c/~<CR>", "|c b a"),
        ("|ab", ":s/a/x/<CR>:s/b/~y/<CR>", "|xxy"),
        ("|a\nb\nc", ":'<,'>s/./x/<CR>", "|a\nb\nc"),
        ("|a\nb\nc", "Vj:s/./x/<CR>", "x\n|x\nc"),
        ("|a\nb\nc", "Vj:<Esc>", "a\n|b\nc"),
    ]);
}

#[test]
fn substitute_confirm() {
    check(&[
        ("|a a a", ":s/a/b/gc<CR>yny", "b a |b"),
        ("|a a a", ":s/a/b/gc<CR>a", "b b |b"),
        ("|a a a", ":s/a/b/gc<CR>nq", "a |a a"),
        ("|a a a", ":s/a/b/gc<CR>l", "|b a a"),
        ("|a\na", ":%s/a/b/c<CR>yy", "b\n|b"),
        ("|a a", ":s/a/b/gc<CR>y<Esc>", "b |a"),
    ]);
    let mut r = Run::new("|a a");
    r.keys(":s/a/b/gc<CR>");
    assert_eq!(r.view.preview(), Some(0..1));
    let line = r.view.command_line().unwrap();
    assert!(line.prompt);
    assert_eq!(line.text, "Replace with b (y/n/a/q/l/^E/^Y)?");
    r.keys("yy");
    assert!(r.view.command_line().is_none());
    r.keys("u");
    assert_eq!(r.text(), "a a");
}

#[test]
fn line_commands() {
    check(&[
        ("|a\nb\nc", ":2<CR>", "a\n|b\nc"),
        ("|a\nb\nc", ":$<CR>", "a\nb\n|c"),
        ("|a\nb\nc", ":2d<CR>", "a\n|c"),
        ("|a\nb\nc", ":2,3d<CR>", "|a"),
        ("|a\nb\nc", ":d 2<CR>", "|c"),
        ("|a\nb\nc", ":.,+1d<CR>", "|c"),
        ("a\n|b\nc", ":-1d<CR>", "|b\nc"),
        ("|a\nb\nc", ":d x<CR>\"xp", "b\n|a\nc"),
        ("|a\nb\nc", ":y<CR>Gp", "a\nb\nc\n|a"),
        ("|a\nb\nc", ":m$<CR>", "b\nc\n|a"),
        ("a\nb\n|c", ":m0<CR>", "|c\na\nb"),
        ("|a\nb\nc", ":1,2m3<CR>", "c\na\n|b"),
        ("|a\nb", ":t.<CR>", "a\n|a\nb"),
        ("|a\nb", ":co$<CR>", "a\nb\n|a"),
        ("|a\nb", ":t0<CR>", "|a\na\nb"),
        ("|a\nb", ":><CR>", "    |a\nb"),
        ("|a\nb", ":>><CR>", "        |a\nb"),
        ("|a\nb", ":%><CR>", "    a\n    |b"),
        ("|    a", ":<<CR>", "|a"),
        ("|a\nb\nc", ":j<CR>", "a| b\nc"),
        ("|a\nb\nc", ":1,3j<CR>", "a b| c"),
        ("|a\n  b", ":j!<CR>", "a|  b"),
        ("|c\na\nb", ":sort<CR>", "|a\nb\nc"),
        ("|c\na\nb", ":sort!<CR>", "|c\nb\na"),
        ("|x10\nx9\nx1", ":sort n<CR>", "|x1\nx9\nx10"),
        ("|b\nA\na", ":sort i<CR>", "|A\na\nb"),
        ("|b\na\nb\na", ":sort u<CR>", "|a\nb"),
        ("|b\na\nz", ":1,2sort<CR>", "|a\nb\nz"),
        ("|a\nb", "yy:pu<CR>", "a\n|a\nb"),
        ("|a\nb", "yiwj:pu!<CR>", "a\n|a\nb"),
        ("|a\nb\nc", ":2ka<CR>'a", "a\n|b\nc"),
        ("|a\nb\nc", ":2mark b<CR>'b", "a\n|b\nc"),
        ("|a\nb\nc", "jma:1<CR>:'a<CR>", "a\n|b\nc"),
        ("|a\nb\nc", ":/c/<CR>", "a\nb\n|c"),
        ("a\nb\n|c", ":?a?<CR>", "|a\nb\nc"),
        ("|a\nb", ":u<CR>", "|a\nb"),
        ("|a\nb", "x:u<CR>:red<CR>", "|\nb"),
    ]);
}

#[test]
fn global_and_normal() {
    check(&[
        ("|a1\nb\na2\nc", ":g/a/d<CR>", "b\n|c"),
        ("|a1\nb\na2\nc", ":v/a/d<CR>", "a1\n|a2"),
        ("|a1\nb\na2\nc", ":g!/a/d<CR>", "a1\n|a2"),
        ("|a\nb\na", ":g/a/s/a/x/<CR>", "x\nb\n|x"),
        ("|a\nb\na", ":g/a/norm Ax<CR>", "ax\nb\na|x"),
        ("|a\na\nb", ":g/a/m0<CR>", "|a\na\nb"),
        ("|1\n2\n3", ":g/^/m0<CR>", "|3\n2\n1"),
        ("|a\nb\nc", ":%norm A;<CR>", "a;\nb;\nc|;"),
        ("|a\nb\nc", ":2,3norm! I-<CR>", "a\n-b\n|-c"),
        ("|a\nb", ":norm dd<CR>", "|b"),
        ("|a\nb", ":norm ix<CR>", "|xa\nb"),
        ("|a\nb\nc", ":g/b/norm ddp<CR>", "a\nc\n|b"),
        ("|x\nb\nx\nb", ":g/x/+1d<CR>", "x\n|x"),
        ("|a\nb", ":g/z/d<CR>", "|a\nb"),
    ]);
    let mut r = Run::new("|a\nb\na");
    r.keys(":g/a/p<CR>");
    assert!(r.effects.contains(&Effect::Message("a\na".into())));
    r.keys(":g/a/<CR>");
    assert!(r.effects.contains(&Effect::Message("a\na".into())));
}

#[test]
fn files_windows_and_tabs() {
    let cases: &[(&str, Effect)] = &[
        (
            ":w<CR>",
            Effect::Write {
                path: None,
                force: false,
            },
        ),
        (
            ":w!<CR>",
            Effect::Write {
                path: None,
                force: true,
            },
        ),
        (
            ":w other.rs<CR>",
            Effect::Write {
                path: Some("other.rs".into()),
                force: false,
            },
        ),
        (":wq<CR>", Effect::WriteClose),
        (":x<CR>", Effect::Close { force: false }),
        (":q<CR>", Effect::Close { force: false }),
        (":q!<CR>", Effect::Close { force: true }),
        (
            ":qa<CR>",
            Effect::QuitAll {
                force: false,
                write: false,
            },
        ),
        (
            ":qa!<CR>",
            Effect::QuitAll {
                force: true,
                write: false,
            },
        ),
        (":wa<CR>", Effect::WriteAll),
        (
            ":wqa<CR>",
            Effect::QuitAll {
                force: false,
                write: true,
            },
        ),
        (
            ":xa<CR>",
            Effect::QuitAll {
                force: false,
                write: true,
            },
        ),
        (
            ":e lib.rs<CR>",
            Effect::Edit {
                path: Some("lib.rs".into()),
                force: false,
            },
        ),
        (
            ":e!<CR>",
            Effect::Edit {
                path: None,
                force: true,
            },
        ),
        (
            ":sp<CR>",
            Effect::Split {
                vertical: false,
                path: None,
            },
        ),
        (
            ":vs b.rs<CR>",
            Effect::Split {
                vertical: true,
                path: Some("b.rs".into()),
            },
        ),
        (
            ":new<CR>",
            Effect::Split {
                vertical: false,
                path: None,
            },
        ),
        (":only<CR>", Effect::CloseOthers),
        (":close<CR>", Effect::Close { force: false }),
        (":tabn<CR>", Effect::NextTab(1)),
        (":tabp<CR>", Effect::NextTab(-1)),
        ("ZZ", Effect::Close { force: false }),
        ("ZQ", Effect::Close { force: true }),
        (
            "<C-w>s",
            Effect::Split {
                vertical: false,
                path: None,
            },
        ),
        (
            "<C-w>v",
            Effect::Split {
                vertical: true,
                path: None,
            },
        ),
        (
            "<C-w><C-v>",
            Effect::Split {
                vertical: true,
                path: None,
            },
        ),
        ("<C-w>w", Effect::Focus(Focus::Next)),
        ("<C-w><C-w>", Effect::Focus(Focus::Next)),
        ("<C-w>W", Effect::Focus(Focus::Previous)),
        ("<C-w>h", Effect::Focus(Focus::Left)),
        ("<C-w>l", Effect::Focus(Focus::Right)),
        ("<C-w>j", Effect::Focus(Focus::Down)),
        ("<C-w><Up>", Effect::Focus(Focus::Up)),
        ("<C-w>c", Effect::Close { force: false }),
        ("<C-w>q", Effect::Close { force: false }),
        ("<C-w>o", Effect::CloseOthers),
        ("gt", Effect::NextTab(1)),
        ("gT", Effect::NextTab(-1)),
        ("3gt", Effect::NextTab(3)),
        ("gd", Effect::GotoDeclaration),
        ("==", Effect::Reindent(0..1)),
        ("=j", Effect::Reindent(0..2)),
    ];
    let mut failures = Vec::new();
    for (keys, effect) in cases {
        let mut r = Run::new("|a\nb");
        r.keys(keys);
        if !r.effects.contains(effect) {
            failures.push(format!("{keys}: expected {effect:?}, got {:?}", r.effects));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    // `:x` and `ZZ` save a changed text first.
    let mut r = Run::new("|a");
    r.keys("x:x<CR>");
    assert_eq!(r.effects, vec![Effect::WriteClose]);
    r.keys("ZZ");
    assert_eq!(r.effects, vec![Effect::WriteClose]);
}

#[test]
fn options_and_listings() {
    let mut r = Run::new("|aaa bbb ccc ddd");
    r.keys(":set tw=7<CR>");
    assert!(r.effects.contains(&Effect::OptionSet {
        name: "textwidth".into(),
        value: "7".into()
    }));
    r.keys("gqq");
    assert_eq!(r.shown(), "aaa bbb\n|ccc ddd");
    r.keys(":set tw?<CR>");
    assert_eq!(r.effects, vec![Effect::Message("textwidth=7".into())]);
    r.keys(":set ic scs<CR>");
    assert!(r.vim.options.ignorecase && r.vim.options.smartcase);
    r.keys(":set noic invscs<CR>");
    assert!(!r.vim.options.ignorecase && !r.vim.options.smartcase);
    r.keys(":set sw=2 et<CR>");
    assert_eq!(r.editor.buffer.indent.width, 2);
    assert!(!r.editor.buffer.indent.use_tabs);
    r.keys(":set noet<CR>>>");
    assert!(r.text().contains("\n\tccc"), "{:?}", r.text());
    r.keys(":set bogus<CR>");
    assert_eq!(
        r.effects,
        vec![Effect::Error("E518: Unknown option: bogus".into())]
    );
    r.keys(":frob<CR>");
    assert_eq!(
        r.effects,
        vec![Effect::Error("E492: Not an editor command: frob".into())]
    );

    let mut r = Run::new("|foo\nbar");
    r.keys("yiwjma\"bdd:reg<CR>");
    let Some(Effect::Message(table)) = r.effects.last() else {
        panic!("no table: {:?}", r.effects);
    };
    assert!(table.contains("  c  \"0   foo"), "{table}");
    assert!(table.contains("  l  \"b   bar^J"), "{table}");
    r.keys(":reg b<CR>");
    let Some(Effect::Message(table)) = r.effects.last() else {
        panic!();
    };
    assert_eq!(table.lines().count(), 2);
    let mut r = Run::new("a\n|b");
    r.keys("ma:marks<CR>");
    let Some(Effect::Message(table)) = r.effects.last() else {
        panic!();
    };
    assert!(table.contains(" a      2    0 b"), "{table}");
    r.keys(":delm a<CR>:marks a<CR>");
    let Some(Effect::Message(table)) = r.effects.last() else {
        panic!();
    };
    assert_eq!(table.lines().count(), 1);
}

#[test]
fn search_highlight() {
    let mut r = Run::new("|a b a");
    r.keys("/a<CR>");
    assert!(r.vim.highlights(&r.editor.buffer, 0..1).is_empty());
    r.keys(":set hls<CR>");
    assert_eq!(r.vim.highlights(&r.editor.buffer, 0..1), vec![0..1, 4..5]);
    r.keys(":noh<CR>");
    assert!(r.effects.contains(&Effect::SearchHighlight(None)));
    assert!(r.vim.highlights(&r.editor.buffer, 0..1).is_empty());
    r.keys("n");
    assert!(r
        .effects
        .iter()
        .any(|e| matches!(e, Effect::SearchHighlight(Some(h)) if h.regex == "a")));
    assert_eq!(r.vim.highlights(&r.editor.buffer, 0..1).len(), 2);
}

#[test]
fn command_line_editing() {
    check(&[
        ("|a\nb\nc", ":3<BS>2<CR>", "a\n|b\nc"),
        ("|a\nb\nc", ":xx<C-u>2<CR>", "a\n|b\nc"),
        ("|a\nb\nc", ":foo bar<C-w><C-w>2<CR>", "a\n|b\nc"),
        ("|a\nb\nc", ":2<Left>3<Del><CR>", "a\nb\n|c"),
        ("|a\nb\nc", ":<BS>j", "a\n|b\nc"),
        ("|a\nb\nc", ":3<Esc>", "|a\nb\nc"),
        ("|a\nb\nc", ":2<CR>:3<CR>gg:<Up><Up><CR>", "a\n|b\nc"),
        ("|a\nb\nc", ":2<CR>:3<CR>gg:<Up><Up><Down><CR>", "a\nb\n|c"),
        (
            "|a\nb\nc",
            ":3<CR>:s/x/y/e<CR>gg:3<C-p><BS>2<CR>",
            "a\n|b\nc",
        ),
        ("|ab\nab", "/b<CR>gg/a<CR>/<Up><Up><CR>", "ab\na|b"),
        ("|foo\nfoo", "yiwj:s/<C-r>\"/x/<CR>", "foo\n|x"),
        ("|foo\nfoo", ":s/<C-r><C-w>/x/<CR>", "|x\nfoo"),
    ]);
    let mut r = Run::new("|ab ab");
    r.keys("w/b");
    assert_eq!(r.view.preview(), Some(4..5));
    r.keys("<Esc>");
    assert_eq!(r.view.preview(), None);
    assert_eq!(r.shown(), "ab |ab");
}

/// Keys with a context that reads files from `files` and runs a pretend
/// shell (`sort`, `rev`, `echo`, `fail`).
fn keys_with_io(r: &mut Run, keys: &str, files: &[(&str, &str)], io: bool) {
    let read = |path: &str| -> Result<String, String> {
        files
            .iter()
            .find(|(p, _)| *p == path)
            .map(|(_, t)| t.to_string())
            .ok_or_else(|| format!("E484: Can't open file {path}"))
    };
    let shell = |cmd: &str, input: &str| -> Result<String, String> {
        let mut lines: Vec<&str> = input.lines().collect();
        match cmd.split_whitespace().next() {
            Some("sort") => {
                lines.sort();
                Ok(lines.iter().map(|l| format!("{l}\n")).collect())
            }
            Some("rev") => Ok(lines
                .iter()
                .map(|l| format!("{}\n", l.chars().rev().collect::<String>()))
                .collect()),
            Some("echo") => Ok(format!("{}\n", &cmd[5..])),
            Some("true") => Ok(String::new()),
            _ => Err(format!("shell returned 1: {cmd}")),
        }
    };
    let ctx = Context {
        file: Some("/w/main.rs"),
        read_file: io.then_some(&read as &dyn Fn(&str) -> Result<String, String>),
        shell: io.then_some(&shell as &dyn Fn(&str, &str) -> Result<String, String>),
        ..Default::default()
    };
    r.effects.clear();
    for key in parse_keys(keys) {
        let o = r.vim.feed_editor(&mut r.view, &mut r.editor, &ctx, key);
        r.effects.extend(o.effects);
    }
}

#[test]
fn buffers_and_tabs() {
    let cases: &[(&str, Vec<Effect>)] = &[
        (":bn<CR>", vec![Effect::NextTab(1)]),
        (":bnext 3<CR>", vec![Effect::NextTab(3)]),
        (":bp<CR>", vec![Effect::NextTab(-1)]),
        (":bprevious 2<CR>", vec![Effect::NextTab(-2)]),
        (":bN<CR>", vec![Effect::NextTab(-1)]),
        (":ls<CR>", vec![Effect::ListBuffers]),
        (":buffers<CR>", vec![Effect::ListBuffers]),
        (":files<CR>", vec![Effect::ListBuffers]),
        (":b 2<CR>", vec![Effect::Buffer("2".into())]),
        (":buffer main<CR>", vec![Effect::Buffer("main".into())]),
        (":1b<CR>", vec![Effect::Buffer("1".into())]),
        (":b<CR>", vec![]),
        (":tabnew<CR>", vec![Effect::NewTab(None)]),
        (
            ":tabnew a.rs<CR>",
            vec![Effect::NewTab(Some("a.rs".into()))],
        ),
        (":tabe b.rs<CR>", vec![Effect::NewTab(Some("b.rs".into()))]),
        (":tabedit<CR>", vec![Effect::NewTab(None)]),
        (":tabclose<CR>", vec![Effect::Close { force: false }]),
        (":tabc!<CR>", vec![Effect::Close { force: true }]),
        (":tabn<CR>", vec![Effect::NextTab(1)]),
    ];
    let mut failures = Vec::new();
    for (keys, want) in cases {
        let mut r = Run::new("|a\nb");
        r.keys(keys);
        if r.effects != *want {
            failures.push(format!("{keys}: {:?}", r.effects));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn read_and_filter() {
    let files = [("x.txt", "one\ntwo\n"), ("bare", "three"), ("empty", "")];
    let cases = [
        ("a\n|b\nc", ":r x.txt<CR>", "a\nb\n|one\ntwo\nc"),
        ("a\n|b\nc", ":r bare<CR>", "a\nb\n|three\nc"),
        ("a\n|b\nc", ":r empty<CR>", "a\n|b\nc"),
        ("a\n|b\nc", ":0r x.txt<CR>", "|one\ntwo\na\nb\nc"),
        ("a\n|b\nc", ":$r x.txt<CR>", "a\nb\nc\n|one\ntwo"),
        ("a\n|b", ":r !echo hi<CR>", "a\nb\n|hi"),
        ("a\n|b", ":r!echo hi<CR>", "a\nb\n|hi"),
        ("|c\nb\na\nz", ":1,3!sort<CR>", "|a\nb\nc\nz"),
        ("|c\nb\na", ":%!sort<CR>", "|a\nb\nc"),
        ("|ab\ncd", ":.!rev<CR>", "|ba\ncd"),
        ("ab\n|cd", ":.!rev<CR>", "ab\n|dc"),
        ("|ab\ncd\nef", ":2,3!true<CR>", "|ab"),
        // One undo step takes each back.
        ("a\n|b\nc", ":r x.txt<CR>u", "a\n|b\nc"),
        ("|c\nb\na", ":%!sort<CR>u", "|c\nb\na"),
    ];
    let mut failures = Vec::new();
    for (before, keys, after) in cases {
        let mut r = Run::new(before);
        keys_with_io(&mut r, keys, &files, true);
        if r.shown() != after {
            failures.push(format!(
                "{before:?} {keys}: {:?} {:?}",
                r.shown(),
                r.effects
            ));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));

    let mut r = Run::new("|a");
    keys_with_io(&mut r, ":r nope<CR>", &files, true);
    assert_eq!(
        r.effects,
        vec![Effect::Error("E484: Can't open file nope".into())]
    );
    keys_with_io(&mut r, ":.!fail<CR>", &files, true);
    assert_eq!(
        r.effects,
        vec![Effect::Error("shell returned 1: fail".into())]
    );
    assert_eq!(r.text(), "a");
    keys_with_io(&mut r, ":!echo hello<CR>", &files, true);
    assert_eq!(r.effects, vec![Effect::Message("hello".into())]);
    keys_with_io(&mut r, ":r x.txt<CR>", &files, false);
    assert_eq!(
        r.effects,
        vec![Effect::Error(
            "E484: Can't open file x.txt: no file access here".into()
        )]
    );
    keys_with_io(&mut r, ":%!sort<CR>", &files, false);
    assert_eq!(
        r.effects,
        vec![Effect::Error(
            "Shell commands are not available here".into()
        )]
    );
    keys_with_io(&mut r, ":r !ls<CR>", &files, false);
    assert_eq!(
        r.effects,
        vec![Effect::Error(
            "Shell commands are not available here".into()
        )]
    );
    assert_eq!(r.text(), "a");
}

#[test]
fn source_command() {
    let files = [
        (
            "rc",
            "\" mine\nnnoremap Q dd\nsource more\nsource gone\nset rnu\nbogus\n",
        ),
        ("more", "nnoremap W x\n"),
        ("loop", "source loop\n"),
    ];
    let mut r = Run::new("|ab\ncd");
    keys_with_io(&mut r, ":so rc<CR>", &files, true);
    assert_eq!(
        r.effects,
        vec![
            Effect::OptionSet {
                name: "relativenumber".into(),
                value: "true".into()
            },
            Effect::Error("line 6: E492: Not an editor command: bogus".into())
        ]
    );
    r.keys("WQ");
    assert_eq!(r.shown(), "|cd");
    keys_with_io(&mut r, ":source gone<CR>", &files, true);
    assert_eq!(
        r.effects,
        vec![Effect::Error("E484: Can't open file gone".into())]
    );
    keys_with_io(&mut r, ":source loop<CR>", &files, true);
    assert!(
        matches!(&r.effects[..], [Effect::Error(e)] if e.contains("E169: Command too recursive")),
        "{:?}",
        r.effects
    );
    keys_with_io(&mut r, ":source rc<CR>", &files, false);
    assert_eq!(
        r.effects,
        vec![Effect::Error(
            "E484: Can't open file rc: no file access here".into()
        )]
    );
}

#[test]
fn new_options() {
    let mut r = Run::new("|a");
    r.keys(":set nu rnu so=4 tm=200 noto<CR>");
    let o = &r.vim.options;
    assert!(o.number && o.relativenumber && !o.timeout);
    assert_eq!((o.scrolloff, o.timeoutlen), (4, 200));
    assert_eq!(
        r.effects,
        vec![
            Effect::OptionSet {
                name: "number".into(),
                value: "true".into()
            },
            Effect::OptionSet {
                name: "relativenumber".into(),
                value: "true".into()
            },
            Effect::OptionSet {
                name: "scrolloff".into(),
                value: "4".into()
            },
            Effect::OptionSet {
                name: "timeoutlen".into(),
                value: "200".into()
            },
            Effect::OptionSet {
                name: "timeout".into(),
                value: "false".into()
            },
        ]
    );
    let steps: &[(&str, Effect)] = &[
        (
            ":set nonu<CR>:set nu?<CR>",
            Effect::Message("nonumber".into()),
        ),
        (
            ":set rnu!<CR>:set rnu?<CR>",
            Effect::Message("norelativenumber".into()),
        ),
        (
            ":set invrnu<CR>:set rnu?<CR>",
            Effect::Message("relativenumber".into()),
        ),
        (
            ":set so+=3<CR>:set so?<CR>",
            Effect::Message("scrolloff=7".into()),
        ),
        (
            ":set so-=10<CR>:set so<CR>",
            Effect::Message("scrolloff=0".into()),
        ),
        (
            ":set tm^=2<CR>:set tm?<CR>",
            Effect::Message("timeoutlen=400".into()),
        ),
        (
            ":set tm&<CR>:set tm?<CR>",
            Effect::Message("timeoutlen=1000".into()),
        ),
        (":set ww?<CR>", Effect::Message("whichwrap=b,s".into())),
        (
            ":set ww+=h,l,h<CR>:set ww?<CR>",
            Effect::Message("whichwrap=b,s,h,l".into()),
        ),
        (
            ":set ww-=s,b<CR>:set ww?<CR>",
            Effect::Message("whichwrap=h,l".into()),
        ),
        (
            ":set ww^=<lt>,><CR>:set ww?<CR>",
            Effect::Message("whichwrap=<,>,h,l".into()),
        ),
        (
            ":set ww=bshl<CR>:set ww?<CR>",
            Effect::Message("whichwrap=b,s,h,l".into()),
        ),
        (
            ":set ww&<CR>:set ww?<CR>",
            Effect::Message("whichwrap=b,s".into()),
        ),
        (
            ":set ww=x<CR>",
            Effect::Error("E474: Invalid argument: whichwrap=x".into()),
        ),
        (
            ":set nosurround<CR>:set surround?<CR>",
            Effect::Message("nosurround".into()),
        ),
        (
            ":set commentary&<CR>:set commentary?<CR>",
            Effect::Message("commentary".into()),
        ),
        (
            ":set nohighlightedyank<CR>:set highlightedyank?<CR>",
            Effect::Message("nohighlightedyank".into()),
        ),
        (":set to<CR>:set to?<CR>", Effect::Message("timeout".into())),
        (
            ":set noso<CR>",
            Effect::Error("E474: Invalid argument: noso".into()),
        ),
        (
            ":set nu=3<CR>",
            Effect::Error("E474: Invalid argument: nu=3".into()),
        ),
        (
            ":set so=x<CR>",
            Effect::Error("E521: Number required after =: so=x".into()),
        ),
        (
            ":set cb+=unnamed<CR>:set cb?<CR>",
            Effect::Message("clipboard=unnamed".into()),
        ),
        (
            ":set cb-=unnamed<CR>:set cb?<CR>",
            Effect::Message("clipboard=".into()),
        ),
        (
            ":set ic&<CR>:set ic?<CR>",
            Effect::Message("noignorecase".into()),
        ),
    ];
    let mut failures = Vec::new();
    for (keys, want) in steps {
        r.keys(keys);
        if r.effects.last() != Some(want) {
            failures.push(format!("{keys}: {:?}", r.effects));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    // Vim's options of no use here are taken without a word.
    r.keys(":set hidden nocompatible ttimeoutlen=10 listchars=tab:>\\<Space>,trail:- \" note<CR>");
    assert!(r.effects.is_empty(), "{:?}", r.effects);
}

#[test]
fn persist_and_restore() {
    let mut r = Run::new("|foo bar\nsecond line\nthird");
    r.keys("\"ayiw\"byyj<C-v>j\"cy");
    r.keys(":let @d = \"a b\\\\ c\\n\"<CR>");
    r.keys("ggmajmB/sec<CR>:s/line/row/g<CR>:echo<CR>");
    r.keys("?foo<CR>x");
    let text = r.vim.persist();
    assert!(text.starts_with("weep-vim 1\n"), "{text}");
    assert!(text.contains("\nreg a c foo\n"), "{text}");
    assert!(text.contains("\nreg b l foo\\sbar\\n\n"), "{text}");
    assert!(text.contains("\nreg c b "), "{text}");
    assert!(text.contains("\nreg d c a\\sb\\\\\\sc\\n\n"), "{text}");
    assert!(text.contains("\nsearch b s 0 - foo\n"), "{text}");
    assert!(text.contains("\nsub line row g\n"), "{text}");
    assert!(
        text.contains("\nmark B 7 /w/main.rs\nmark a 0 /w/main.rs\n"),
        "{text}"
    );
    assert!(text.contains("\nhistory : s/line/row/g\n"), "{text}");
    assert!(text.contains("\nhistory / sec\nhistory / foo\n"), "{text}");

    // Another engine takes it back whole.
    let mut back = Run::new("|oo bar\nsecond line\nthird foo");
    back.vim.restore(&text);
    assert_eq!(back.vim.persist(), text);
    back.keys("`B");
    assert_eq!(back.shown(), "oo bar\n|second line\nthird foo");
    back.keys("n");
    assert_eq!(back.shown(), "oo bar\nsecond line\nthird |foo");
    back.keys("\"ap");
    assert_eq!(back.shown(), "oo bar\nsecond line\nthird ffo|ooo");
    back.keys("`B:s<CR>");
    assert_eq!(back.shown(), "oo bar\n|second row\nthird ffoooo");

    // Anything cut short or garbled is passed over, never a panic.
    for end in 0..=text.len() {
        if text.is_char_boundary(end) {
            let mut v = Vim::new();
            v.restore(&text[..end]);
        }
    }
    let mut v = Vim::new();
    v.restore("weep-vim 1\nreg a x y\nreg ab c y\nreg a c \\q\nmark a x /f\nsearch f e 1 2\nhistory : \\0\nnonsense\nreg z c ok\n");
    assert_eq!(v.persist(), "weep-vim 1\nreg z c ok\n");
    let mut v = Vim::new();
    assert!(!v.restore("weep-vim 2\nreg z c ok\n"));
    assert_eq!(v.persist(), "weep-vim 1\n");
}
