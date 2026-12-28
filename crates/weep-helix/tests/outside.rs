//! The buffer edited outside the engine between two keys (a save's trim, a
//! reload from disk, another view's edit) at every point where the view
//! keeps a position: nothing panics, and what was kept is where its text
//! went.

mod common;

use common::Run;
use weep_helix::*;
use weep_text::Cursor;

/// Another view's edit: the range (chars) replaced.
fn other_view(run: &mut Run, range: std::ops::Range<usize>, text: &str) {
    let mut other = Cursor::new(&run.editor.buffer);
    other.replace_range(&mut run.editor.buffer, range, text);
}

/// The file reloaded with another text.
fn reload(run: &mut Run, text: &str) {
    run.editor.buffer.set_text(text);
}

#[test]
fn a_regex_prompt_goes_on_after_the_text_shrank() {
    // Select, split, keep and remove, open over the whole text while a save
    // trims every line, or a reload leaves two chars.
    for open in ["s", "S", "K", "<A-K>", "/", "?"] {
        for keys in ["o", "o<ret>", "<esc>", "<ret>", "o<esc>"] {
            let mut run = Run::new("one   \ntwo   \nfoo   \n");
            run.keys("%");
            run.keys(open);
            run.editor.buffer.trim_trailing_whitespace(&[]);
            run.keys(keys);
            let mut run = Run::new("one   \ntwo   \nfoo   \n");
            run.keys("%<A-s>");
            run.keys(open);
            reload(&mut run, "o\n");
            run.keys(keys);
            run.keys("<esc>d");
        }
    }
}

#[test]
fn a_prompt_works_on_the_text_it_was_opened_for() {
    // Two lines put in above: the selection is still the one line.
    let mut run = Run::new("a b\nc d\n");
    run.keys("jxs");
    other_view(&mut run, 0..0, "x y\nz w\n");
    run.keys("\\w<ret>d");
    assert_eq!(run.text(), "x y\nz w\na b\n \n");
    // While its result is shown, too, and Escape puts the same text back.
    let mut run = Run::new("a b\nc d\n");
    run.keys("jxs\\w");
    other_view(&mut run, 0..0, "x y\n");
    run.keys("<esc>d");
    assert_eq!(run.text(), "x y\na b\n");
}

#[test]
fn the_selections_stay_on_their_text() {
    // Two that touch stay two though the cursor joins them.
    let mut run = Run::new("ab\ncd\n");
    run.keys("xs\\w<ret>");
    other_view(&mut run, 0..0, "zz\n");
    run.keys("rX");
    assert_eq!(run.shown(), "zz\n^X|*^X|\ncd\n");
    // Text gone from under them.
    let mut run = Run::new("one two\nthree four\n");
    run.keys("%s\\w+<ret>");
    reload(&mut run, "");
    run.keys("d");
    run.keys("iq<esc>");
    assert_eq!(run.text(), "q");
}

#[test]
fn the_jumplist_and_the_last_change_move_with_the_text() {
    // The view's own edits (as hx 25.07.1) and another's.
    let nine = "0\n1\n2\n3\n4\n5\n6\n7\n8\n";
    let mut run = Run::new(nine);
    run.keys("3j<C-s>gg2xd<C-o>d");
    assert_eq!(run.text(), "2\n\n4\n5\n6\n7\n8\n");
    let mut run = Run::new(nine);
    run.keys("3j<C-s>gg");
    other_view(&mut run, 0..0, "new\n");
    run.keys("<C-o>d");
    assert_eq!(run.text(), "new\n0\n1\n2\n\n4\n5\n6\n7\n8\n");
    let mut run = Run::new(nine);
    run.keys("3jrXgg");
    other_view(&mut run, 0..0, "new\n");
    run.keys("g.d");
    // After the X, on the line's break.
    assert_eq!(run.text(), "new\n0\n1\n2\nX4\n5\n6\n7\n8\n");
    // Places past the end of what is left.
    let mut run = Run::new(nine);
    run.keys("ge<C-s>rXgg");
    reload(&mut run, "0");
    run.keys("<C-o>d<C-i><C-o>g.");
}

#[test]
fn a_waiting_key_acts_on_the_text_there_is() {
    // `gw`'s labels go with their words; a word gone takes its label along.
    let mut run = Run::new("one two three\n");
    run.keys("gw");
    other_view(&mut run, 0..0, "zz ");
    assert_eq!(
        run.view.jump_labels(&run.editor.buffer)[0],
        (7, "aa".to_string())
    );
    run.keys("aa");
    assert_eq!(run.shown(), "zz one ^two| three\n");
    let mut run = Run::new("one two three\n");
    run.keys("gwa");
    reload(&mut run, "o\n");
    run.keys("a");
    // Every other key that waits for one, and a count, a register, a menu.
    for keys in [
        "f", "t", "F", "T", "r", "\"", "ms", "md", "mr", "mr(", "mi", "ma", "g", "m", "z", "Z",
        "]", "[", "<space>", "<C-w>", "5", "\"a", "v", "vf",
    ] {
        for then in [
            "o", "w", "p", "(", "a", "e", "d", ".", "h", "j", "k", "l", "s", "g",
        ] {
            let mut run = Run::new("one (two) three\nfour\n\nfive six\n");
            run.changes = Some(vec![0..1, 3..4]);
            run.keys("ge<A-o>vgg");
            run.keys(keys);
            reload(&mut run, "o");
            run.keys(then);
            run.keys("<esc><esc>d");
        }
    }
}

#[test]
fn insert_mode_goes_on_after_a_reload() {
    for enter in ["i", "a", "c", "o", "I", "A", "Cwi", "wCa"] {
        for keys in [
            "x<esc>d",
            "<C-r>.<esc>d",
            "<C-r>#<esc>",
            "<C-r>\"<esc>",
            "<C-w><esc>",
            "<up>x<esc>.",
        ] {
            let mut run = Run::new("one two\nthree four\nfive\n");
            run.keys("%y,wde");
            run.keys(enter);
            run.keys("q");
            reload(&mut run, "o");
            run.keys(keys);
            run.keys("u.U");
        }
    }
    // The selection behind the caret, read by its register, is what is left.
    let mut run = Run::new("one two three\n");
    run.keys("%i");
    reload(&mut run, "one\n");
    run.keys("<C-r>.<esc>");
    assert_eq!(run.text(), "one\none\n");
}

#[test]
fn what_alt_o_grew_from_is_forgotten_with_the_text() {
    struct Tree;
    impl Syntax for Tree {
        fn expand(&self, _: std::ops::Range<usize>) -> Option<std::ops::Range<usize>> {
            Some(0..7)
        }
        fn shrink(&self, _: std::ops::Range<usize>, _: usize) -> Option<std::ops::Range<usize>> {
            None
        }
        fn sibling(&self, _: std::ops::Range<usize>, _: bool) -> Option<std::ops::Range<usize>> {
            None
        }
        fn objects(&self, _: ObjectKind) -> Vec<std::ops::Range<usize>> {
            // Of a text longer than what is there now.
            vec![0..7, 90..99]
        }
    }
    let mut run = Run::new("one two\n");
    run.keys_with("w<A-o>", Some(&Tree), 0, 40);
    reload(&mut run, "o\n");
    run.keys_with("<A-i>", Some(&Tree), 0, 40);
    run.keys_with("maf]f[fmifmae]e", Some(&Tree), 0, 40);
}

#[test]
fn a_macro_recorded_meanwhile_keeps_its_keys() {
    let mut run = Run::new("one two\nthree\n");
    run.keys("Qwd");
    reload(&mut run, "a b c\n");
    run.keys("Q");
    run.keys("ggq");
    assert_eq!(run.text(), "b c\n");
}

#[test]
fn an_edit_longer_ago_than_the_log_remembers_clamps() {
    let mut run = Run::new("one two three four\n");
    run.keys("ge<C-s>gl<C-s>iab");
    for _ in 0..600 {
        other_view(&mut run, 0..1, "o");
    }
    reload(&mut run, "on");
    run.keys("<esc><C-o><C-o>d");
}

/// Random keys with random edits from outside between them.
#[test]
fn no_mix_of_keys_and_outside_edits_panics() {
    const KEYS: &str = "h j k l w b e W B E f t F T r R ~ ` i a I A o O . u U y p P > < d c C s S \
        K / ? n N * ; , ( ) % x X J & _ v G g m z Z [ ] Q q \" 1 2 3 9 # a x g m p \
        <esc> <esc> <esc> <ret> <ret> <backspace> <A-.> <A-s> <A-minus> <A-_> <A-;> <A-:> <A-,> \
        <A-C> <A-(> <A-)> <A-x> <A-J> <A-K> <A-o> <A-i> <A-p> <A-n> <A-a> <A-I> <A-e> <A-b> \
        <A-c> <A-d> <A-`> <A-u> <A-U> <A-*> <C-a> <C-x> <C-o> <C-i> <C-s> <C-r> <C-w> <C-u> \
        <C-k> <C-d> <C-f> <C-b> <up> <down> <left> <right> <home> <end> <del> <tab> : : g w \
        ma mi ms md mr gw ]p [p ]a [a ]g [g mig .";
    const TEXTS: &[&str] = &[
        "",
        "\n",
        "é",
        "one two\nthree (four, five)  \n\n  six\n",
        "fn a(x, y) { b(c, d); }\n\n\"q\" 'r' [1, 2]\n",
        "    élan   \n\t12 0x1f\n\n\n",
    ];
    let keys: Vec<&str> = KEYS.split_whitespace().collect();
    let mut seed = 0x9e3779b97f4a7c15u64;
    let mut next = |n: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed % n as u64) as usize
    };
    for round in 0..600 {
        let mut run = Run::new(TEXTS[round % TEXTS.len()]);
        run.indenter = round % 2 == 0;
        run.changes = Some(vec![0..1, 2..2, 40..50]);
        let mut said = String::new();
        for _ in 0..60 {
            let len = run.editor.buffer.len_chars();
            match next(8) {
                0 => {
                    let text = TEXTS[next(TEXTS.len())];
                    said.push_str(&format!(" reload{text:?}"));
                    reload(&mut run, text);
                }
                1 => {
                    let a = next(len + 1);
                    let b = (a + next(9)).min(len);
                    said.push_str(&format!(" {a}..{b}"));
                    other_view(&mut run, a..b, ["", "zé", "\n\n"][next(3)]);
                }
                2 => {
                    said.push_str(" trim");
                    run.editor.buffer.trim_trailing_whitespace(&[]);
                }
                3 => {
                    said.push_str(" undo");
                    let mut other = Cursor::new(&run.editor.buffer);
                    other.undo(&mut run.editor.buffer);
                }
                _ => {
                    let key = keys[next(keys.len())];
                    said.push(' ');
                    said.push_str(key);
                    let run = &mut run;
                    let ok = std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || {
                        run.keys(key);
                    }));
                    assert!(ok.is_ok(), "round {round}:{said}");
                }
            }
            if run.editor.buffer.len_chars() > 20_000 {
                break;
            }
        }
    }
}
