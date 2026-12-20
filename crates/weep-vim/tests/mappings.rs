mod common;
use common::*;
use weep_vim::*;

/// A run whose engine has sourced `vimrc` first.
fn with(vimrc: &str, before: &str) -> Run {
    let mut run = Run::new(before);
    let errors = run.vim.source(vimrc);
    assert!(errors.is_empty(), "{errors:?}");
    run
}

/// Each case (`vimrc`, `before`, keys, `after`) on a fresh engine.
fn check_mapped(cases: &[(&str, &str, &str, &str)]) {
    let mut failures = Vec::new();
    for (vimrc, before, keys, after) in cases {
        let mut run = with(vimrc, before);
        run.keys(keys);
        let got = run.shown();
        if got != *after {
            failures.push(format!(
                "{vimrc:?} {before:?} + {keys:?}: expected {after:?}, got {got:?}"
            ));
        }
    }
    assert!(
        failures.is_empty(),
        "{} failed:\n{}",
        failures.len(),
        failures.join("\n")
    );
}

fn timeout(run: &mut Run) {
    let ctx = Context::default();
    let o = run.vim.timeout(
        &mut run.view,
        &mut run.editor.buffer,
        &mut run.editor.cursor,
        &ctx,
    );
    run.effects = o.effects;
}

#[test]
fn normal_mode() {
    check_mapped(&[
        ("nnoremap x dd", "|a\nb", "x", "|b"),
        ("nnoremap <Space>d dd", "|a\nb", " d", "|b"),
        // A noremap's right side is not mapped again, a map's is.
        ("nnoremap d x\nnmap X dd", "|abc\ndef", "X", "|c\ndef"),
        ("nnoremap d x\nnnoremap X dd", "|abc\ndef", "X", "|def"),
        // A right side starting with its left side: that key not again.
        ("nmap l lx", "|abc", "l", "a|c"),
        // A count goes to the mapping's first command.
        ("nnoremap <leader>d dd", "|a\nb\nc\nd", "2\\d", "|c\nd"),
        ("nnoremap Q dw", "|a b c d", "2Q", "|c d"),
        // A count's 0 is no mapping; 0 alone is.
        ("nnoremap 0 ^", "  ab|c", "0", "  |abc"),
        ("nnoremap 0 ^", "|abcdefghijkl", "10l", "abcdefghij|kl"),
        // The char a command takes is not mapped.
        ("nnoremap x dd", "|abxc", "fx", "ab|xc"),
        ("nnoremap x dd", "|abc", "rx", "|xbc"),
        ("nnoremap x dd", "|abc", "mxl`x", "|abc"),
        // Names in any case, function keys, Ctrl and Alt chords.
        (
            "nnoremap <f2> x\nnnoremap <C-J> dd",
            "|ab\nc",
            "<F2><C-j>",
            "|c",
        ),
        (
            "nnoremap <A-x> x\nnnoremap <M-y> x",
            "|abc",
            "<A-x><M-y>",
            "|c",
        ),
        ("nnoremap <S-x> dd", "|a\nb", "X", "|b"),
        ("nnoremap Q a<Bar><Bslash><lt><Esc>", "|a", "Q", "a|\\|<"),
        ("nnoremap Q a\\|<Esc>", "|a", "Q", "a||"),
        // <Nop> takes the key away.
        ("nnoremap x <Nop>", "|abc", "x", "|abc"),
        // A failure ends the mapping's keys.
        ("nnoremap Q jx", "|abc", "Q", "|abc"),
        ("nnoremap Q jx", "|abc\ndef", "Q", "abc\n|ef"),
        // Escape drops the keys waiting with what was pending.
        ("nnoremap ,, dd", "|abc", ",<Esc>x", "|bc"),
    ]);
}

#[test]
fn modes() {
    check_mapped(&[
        // Operator pending.
        ("onoremap L $", "a|bc def", "dL", "|a"),
        ("onoremap L $", "|a\nb\nc", "L", "a\nb\n|c"),
        ("onoremap p ip", "|a\nb\n\nc", "dp", "|\nc"),
        // Visual: `v` for visual and select, `x` visual only.
        ("xnoremap L $", "|abc def", "vLd", "|"),
        ("vnoremap L $", "|abc def", "vLd", "|"),
        ("snoremap L $", "|abc def", "vLd", "|bc def"),
        ("nnoremap L $", "|abc def", "vLd", "|bc def"),
        // Insert, with Escape as its right side.
        ("inoremap jk <Esc>", "|", "iabjk", "a|b"),
        ("inoremap jk <Esc>", "|", "iajx<Esc>", "aj|x"),
        ("inoremap <C-l> <Right>", "|ab", "i<C-l>x<Esc>", "a|xb"),
        // Command line.
        ("cnoremap <C-a> <Home>", "|a", ":/a/b/<C-a>s<CR>", "|b"),
        // `map` is normal, visual, select and operator pending; `map!`
        // insert and command line.
        ("map Q $", "|ab cd", "dQ", "|"),
        ("map! QQ <Esc>", "|", "iaQQ", "|a"),
        ("noremap! QQ <Esc>", "|xy", ":QQx", "|y"),
    ]);
}

#[test]
fn waits_and_timeouts() {
    // A whole mapping that starts a longer one waits for the timer.
    let mut r = with("nnoremap , x\nnnoremap ,, dd", "|abc\ndef");
    r.keys(",");
    assert_eq!(r.effects, vec![Effect::Timeout(1000)]);
    assert!(r.consumed);
    assert_eq!(r.view.pending_keys(), ",");
    assert_eq!(r.shown(), "|abc\ndef");
    timeout(&mut r);
    assert_eq!(r.shown(), "|bc\ndef");
    assert_eq!(r.view.pending_keys(), "");
    // Nothing waits: a stray timer does nothing.
    timeout(&mut r);
    assert!(r.effects.is_empty());
    r.keys(",,");
    assert_eq!(r.shown(), "|def");
    // Keys that go on past every mapping run the whole one first.
    let mut r = with("nnoremap , x\nnnoremap ,, dd", "|abc");
    r.keys(",l");
    assert_eq!(r.shown(), "b|c");

    // The start of a longer mapping alone waits too, then goes on
    // unmapped.
    let mut r = with("nnoremap dwz dd", "|ab cd ef");
    r.keys("dw");
    assert_eq!(r.effects, vec![Effect::Timeout(1000); 2]);
    assert_eq!(r.view.pending_keys(), "dw");
    r.keys("l");
    assert_eq!(r.shown(), "c|d ef");
    let mut r = with("nnoremap dwz dd", "|ab cd ef");
    r.keys("dw");
    timeout(&mut r);
    assert_eq!(r.shown(), "|cd ef");

    // Insert mode: the key waits, then types.
    let mut r = with("inoremap jk <Esc>", "|");
    r.keys("ij");
    assert_eq!(r.text(), "");
    assert_eq!(r.view.pending_keys(), "j");
    timeout(&mut r);
    assert_eq!(r.shown(), "j|");
    assert_eq!(r.view.mode(), Mode::Insert);

    // <nowait> runs at once; without `timeout` the wait has no timer.
    let mut r = with("nnoremap <nowait> , x\nnnoremap ,, dd", "|abc");
    r.keys(",");
    assert_eq!(r.shown(), "|bc");
    let mut r = with("set notimeout tm=300\nnnoremap , x\nnnoremap ,, dd", "|abc");
    r.keys(",");
    assert!(r.effects.is_empty());
    r.vim.options.timeout = true;
    r.keys(",");
    assert_eq!(r.effects, vec![]);
    assert_eq!(r.shown(), "|");
    let mut r = with("set tm=300\nnnoremap , x\nnnoremap ,, dd", "|abc");
    r.keys(",");
    assert_eq!(r.effects, vec![Effect::Timeout(300)]);
}

#[test]
fn recursion_limit() {
    let mut r = with("nmap a b\nnmap b a", "|abc");
    r.keys("a");
    assert_eq!(
        r.effects,
        vec![Effect::Error("E223: recursive mapping".into())]
    );
    assert_eq!(r.shown(), "|abc");
    // The engine is usable after it.
    r.keys("x");
    assert_eq!(r.shown(), "|bc");
}

#[test]
fn leaders() {
    check_mapped(&[
        (
            "let mapleader = \",\"\nnnoremap <leader>x x",
            "|abc",
            ",x",
            "|bc",
        ),
        (
            "let g:mapleader=\"\\<Space>\"\nnnoremap <Leader>x x",
            "|abc",
            " x",
            "|bc",
        ),
        (
            "let mapleader = ' '\nnnoremap <leader>x x",
            "|abc",
            " x",
            "|bc",
        ),
        (
            "let maplocalleader = '_'\nnnoremap <LocalLeader>x x",
            "|abc",
            "_x",
            "|bc",
        ),
        // The leader as it was when the mapping was made.
        (
            "nnoremap <leader>x dd\nlet mapleader = ','",
            "|a\nb",
            "\\x",
            "|b",
        ),
        (
            "nnoremap <leader>x dd\nlet mapleader = ','",
            "|a\nb",
            ",x",
            "|\nb",
        ),
    ]);
}

#[test]
fn actions() {
    let mut r = with(
        "nnoremap <leader>r <Action>(RenameElement)\nnnoremap Q x<action>(a)x",
        "|abc",
    );
    // Each key that may start a longer mapping restarts the timer.
    r.keys("\\r");
    assert_eq!(
        r.effects,
        vec![
            Effect::Timeout(1000),
            Effect::Action("RenameElement".into())
        ]
    );
    r.keys("3\\r");
    assert_eq!(
        r.effects[1..],
        vec![Effect::Action("RenameElement".into()); 3]
    );
    assert_eq!(r.view.pending_keys(), "");
    r.keys("Q");
    assert_eq!(r.effects, vec![Effect::Action("a".into())]);
    assert_eq!(r.shown(), "|c");
    r.keys(":action editor/go-to-next-problem<CR>");
    assert_eq!(
        r.effects,
        vec![Effect::Action("editor/go-to-next-problem".into())]
    );
    r.keys(":action<CR>");
    assert_eq!(
        r.effects,
        vec![Effect::Error("E471: Argument required".into())]
    );
}

#[test]
fn map_commands() {
    let mut r = Run::new("|abc");
    r.keys(":nnoremap Q x<CR>Q");
    assert_eq!(r.shown(), "|bc");
    // `<lt>` types a `<`, so the right side can hold a key's name.
    r.keys(":nmap <lt>leader>w dw<CR>:nmap<CR>");
    assert_eq!(
        r.effects,
        vec![Effect::Message(
            "n  Q           * x\nn  \\w            dw".into()
        )]
    );
    r.keys(":map Z x| imap Z y<CR>:map<CR>");
    let Some(Effect::Message(m)) = r.effects.last() else {
        panic!("{:?}", r.effects);
    };
    assert_eq!(
        m,
        "n  Q           * x\n   Z             x\nn  \\w            dw"
    );
    r.keys(":map!<CR>");
    assert_eq!(
        r.effects,
        vec![Effect::Message("i  Z             y".into())]
    );
    r.keys(":nmap \\<CR>");
    assert_eq!(
        r.effects,
        vec![Effect::Message("n  \\w            dw".into())]
    );
    r.keys(":vnoremap <lt>silent> <lt>Space>v y<CR>:xmap<CR>");
    assert_eq!(
        r.effects,
        vec![Effect::Message(
            "x  <Space>v    * y\nx  Z             x".into()
        )]
    );
    r.keys(":nunmap Z<CR>:map Z<CR>");
    assert_eq!(
        r.effects,
        vec![Effect::Message("vo Z             x".into())]
    );
    r.keys(":unmap Z<CR>:map Z<CR>");
    assert_eq!(r.effects, vec![Effect::Message("No mapping found".into())]);
    r.keys(":unmap Z<CR>");
    assert_eq!(
        r.effects,
        vec![Effect::Error("E31: No such mapping".into())]
    );
    r.keys(":nmap <lt>expr> Q x<CR>");
    assert_eq!(
        r.effects,
        vec![Effect::Error("<expr> mappings are not supported".into())]
    );
    r.keys(":nmap <lt>unique> Q x<CR>");
    assert_eq!(
        r.effects,
        vec![Effect::Error("E227: Mapping already exists for Q".into())]
    );
    r.keys(":nmap! Q x<CR>");
    assert_eq!(r.effects, vec![Effect::Error("E477: No ! allowed".into())]);
    r.keys(":nmapclear<CR>:nmap<CR>");
    assert_eq!(r.effects, vec![Effect::Message("No mapping found".into())]);
    r.keys(":mapclear!<CR>:imap<CR>");
    assert_eq!(r.effects, vec![Effect::Message("No mapping found".into())]);
}

#[test]
fn ctrl_chords_and_clearing() {
    let mut vim = Vim::new();
    assert!(vim.mapped_ctrl_chords().is_empty());
    vim.source(
        "nnoremap <C-h> <C-w>h\ninoremap <C-L> x\ncmap <C-[>x y\nnmap <C-Space> x\nnmap ab <C-k>",
    );
    assert_eq!(vim.mapped_ctrl_chords(), vec!['[', 'h', 'l']);
    vim.clear_mappings();
    assert!(vim.mapped_ctrl_chords().is_empty());
}

#[test]
fn mappings_are_listed_once_with_their_modes() {
    let mut vim = Vim::new();
    assert!(vim.mappings().is_empty());
    let errors = vim.source(
        "let mapleader = \" \"\n\
         nnoremap <leader>ff <Action>(goto/file)\n\
         xnoremap <leader>ff <Action>(goto/file)\n\
         nmap j gj\n\
         inoremap <C-l> <Nop>\n",
    );
    assert!(errors.is_empty(), "{errors:?}");
    let m = vim.mappings();
    assert_eq!(m.len(), 3, "{m:?}");
    assert_eq!(m[0].lhs_text, "<Space>ff");
    assert_eq!(m[0].modes, ["normal", "visual"]);
    assert_eq!(m[0].actions, ["goto/file"]);
    assert_eq!(m[0].rhs_text, "<Action>(goto/file)");
    assert!(m[0].noremap);
    assert_eq!(
        (m[1].lhs_text.as_str(), m[1].rhs_text.as_str()),
        ("j", "gj")
    );
    assert!(!m[1].noremap && m[1].actions.is_empty());
    assert_eq!(m[2].modes, ["insert"]);
    assert_eq!(m[2].rhs_text, "<Nop>");
    assert_eq!(m[2].lhs, parse_keys("<C-l>"));
}

#[test]
fn normal_command_and_macros() {
    check_mapped(&[
        // `:normal` maps, `:normal!` does not.
        ("nnoremap x dd", "|a\nb", ":normal x<CR>", "|b"),
        ("nnoremap x dd", "|ab\nc", ":normal! x<CR>", "|b\nc"),
        ("nnoremap x dd", "|a\nb\nc", ":%normal x<CR>", "|"),
        // `:normal`'s last keys do not wait.
        (
            "nnoremap , x\nnnoremap ,, dd",
            "|abc",
            ":normal ,<CR>",
            "|bc",
        ),
        // A macro keeps what the mappings made of the keys.
        ("inoremap jk <Esc>", "|a\nb", "qaIXjkjq@a", "Xa\n|Xb"),
    ]);
}

#[test]
fn vimrc() {
    let mut vim = Vim::new();
    let errors = vim.source(
        "\" a comment\n\
         set nocompatible\n\
         \n\
         syntax on\n\
         filetype plugin indent on\n\
         colorscheme desert\n\
         call plug#begin()\n\
         Plug 'tpope/vim-surround'\n\
         call plug#end()\n\
         let g:airline_theme = 'dark'\n\
         augroup mine\n\
           autocmd!\n\
           autocmd BufWrite * nonsense\n\
         augroup END\n\
         if has('ide')\n\
           if 1\n\
             set bogus\n\
           endif\n\
           frob\n\
         endif\n\
         :set ignorecase smartcase so=5 rnu\n\
         set ww+=h,l | set hidden\n\
         nnoremap Q\n\
         \\ x\n\
         s/a/b/\n\
         2d\n\
         frob\n\
         set bogus\n\
         source ~/.vimrc.local\n\
         nnoremap W x\r\n",
    );
    assert_eq!(
        errors,
        vec![
            "line 25: E492: Not a command without an editor: s/a/b/",
            "line 26: E492: Not a command without an editor: 2d",
            "line 27: E492: Not a command without an editor: frob",
            "line 28: E518: Unknown option: bogus",
            "line 29: E484: Can't open file ~/.vimrc.local: a vimrc read alone has no file access",
        ]
    );
    let o = &vim.options;
    assert!(o.ignorecase && o.smartcase && o.relativenumber && o.surround);
    assert_eq!(o.scrolloff, 5);
    assert_eq!(o.whichwrap, "b,s,h,l");
    // Every line ran, the continued one included.
    let mut r = Run::new("|abcd");
    r.vim = vim;
    r.keys("QW");
    assert_eq!(r.shown(), "|cd");

    // IdeaVim's plugin lines turn the plugins on.
    let mut vim = Vim::new();
    vim.options.surround = false;
    vim.options.commentary = false;
    vim.options.highlightedyank = false;
    vim.source("Plug 'tpope/vim-commentary'\nPlug 'machakann/vim-highlightedyank'");
    assert!(!vim.options.surround && vim.options.commentary && vim.options.highlightedyank);
    vim.source("set surround nocommentary");
    assert!(vim.options.surround && !vim.options.commentary);
}

#[test]
fn notation() {
    let keys = parse_keys("<F1><f12><S-F3><Bslash><BAR><nl><S-a><M-x><a-X><C-S-x><Ins>");
    assert_eq!(keys[0], Key::named(KeyCode::F(1)));
    assert_eq!(keys[1], Key::named(KeyCode::F(12)));
    assert!(keys[2].shift && keys[2].code == KeyCode::F(3));
    assert_eq!(keys[3], Key::char('\\'));
    assert_eq!(keys[4], Key::char('|'));
    assert_eq!(keys[5], Key::ctrl('j'));
    assert_eq!(keys[6], Key::char('A'));
    assert!(keys[7].alt && keys[7].code == KeyCode::Char('x'));
    assert!(keys[8].alt && keys[8].code == KeyCode::Char('X'));
    assert_eq!(keys[9], Key::ctrl('x'));
    assert_eq!(keys[10], Key::named(KeyCode::Insert));
    assert_eq!(parse_keys("<F13>").len(), 5);
    // Function keys go through a register and back.
    let text = weep_vim::key::keys_to_register(&keys[..3]);
    assert_eq!(weep_vim::key::register_to_keys(&text), keys[..3]);
    assert_eq!(keys[2].to_string(), "<S-F3>");
}

#[test]
fn function_keys() {
    // Unmapped, an F key is left to the app (Fleet's shortcuts), with no beep.
    let mut run = Run::new("|ab");
    run.keys("<F5>");
    assert!(!run.consumed);
    assert!(run.effects.is_empty(), "{:?}", run.effects);
    assert_eq!(run.shown(), "|ab");
    // Mapped, the engine takes it.
    let mut run = with("nnoremap <F5> x", "|ab");
    run.keys("<F5>");
    assert!(run.consumed);
    assert_eq!(run.shown(), "|b");
}

#[test]
fn ctrl_chords_by_the_modes_that_take_them() {
    let modes = |c: char| Vim::ctrl_chord_modes(c).names();
    let all = ["normal", "visual", "insert"];
    for c in ['a', 'd', 'e', 'u', 'w', 'y', 'h', 'j', 'm', 'n', 'p'] {
        assert_eq!(modes(c), all, "Ctrl+{c}");
    }
    // Insert mode leaves Ctrl+B, F, X, V, Q to the app (cut, paste...).
    for c in ['b', 'f', 'g', 'q', 'v', 'x'] {
        assert_eq!(modes(c), ["normal", "visual"], "Ctrl+{c}");
    }
    assert_eq!(modes('o'), ["normal", "insert"]);
    assert_eq!(modes('r'), ["normal", "insert"]);
    assert_eq!(modes('i'), ["normal"]);
    assert_eq!(modes('t'), ["insert"]);
    // Escape's chords: normal mode with nothing to end leaves them.
    assert_eq!(modes('['), ["visual", "insert"]);
    assert_eq!(modes('c'), ["visual", "insert"]);
    // No meaning in any mode: the app's.
    for c in ['s', 'l', 'k'] {
        assert!(!Vim::ctrl_chord_modes(c).any(), "Ctrl+{c}");
    }
    assert!(Vim::ctrl_chord_modes('d').all());
}
