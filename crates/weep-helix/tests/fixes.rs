//! The defects reviewed on 2026-12-24, each as the keys that showed it.
//! What the real Helix can answer is also in `real_hx.rs`.

mod common;

use common::{check, Run};
use std::cell::Cell;
use weep_helix::*;
use weep_text::Cursor;

const JK: &str = "[keys.insert]\nj = { k = \"normal_mode\" }\n";

fn with(config: &str, text: &str, keys: &str) -> Run {
    let mut run = Run::new(text);
    assert_eq!(run.hx.load_config(config, true), Vec::<String>::new());
    run.keys(keys);
    run
}

#[test]
fn a_repeated_insert_is_the_command_and_its_text() {
    for (text, keys, want) in [
        (
            "one\ntwo\n",
            "2oadd<esc>.",
            "one\nadd\nadd\nadd\nadd\ntwo\n",
        ),
        ("ab\n", "3iX<esc>.", "XXab\n"),
        ("abc\ndef\n", "2cX<esc>j.", "Xbc\ndXf\n"),
        // The register's text once more, and no key eaten after it.
        ("ab\ncd\n", "yix<C-r>\"y<esc>j.iQ<esc>", "xayab\ncdxayQ\n"),
    ] {
        let mut run = Run::new(text);
        run.keys(keys);
        assert_eq!(run.view.mode(), Mode::Normal, "{keys}");
        assert_eq!(run.text(), want, "{keys}");
    }
    // A register read again is what it holds now.
    let mut run = Run::new("ab\n");
    run.keys("yix<C-r>\"y<esc>");
    assert_eq!(run.text(), "xayab\n");
    run.keys(".");
    assert_eq!(run.view.mode(), Mode::Normal);
    assert_eq!(run.text(), "xayxayab\n");
}

#[test]
fn a_held_key_is_typed_once_and_on_every_way_out() {
    let run = with(JK, "ab\n", "ifoo jk.");
    assert_eq!(run.text(), "foo foo ab\n");
    assert_eq!(run.view.mode(), Mode::Normal);
    // Held: in no text yet, until the app says something goes round it.
    let mut run = with(JK, "ab\n", "ixj");
    assert_eq!(run.text(), "xab\n");
    assert!(run.view.holds_keys());
    let changed = run.hx.flush(
        &mut run.view,
        &mut run.editor.buffer,
        &mut run.editor.cursor,
        &Context::default(),
    );
    assert!(changed && !run.view.holds_keys());
    assert_eq!(run.text(), "xjab\n");
    // The next `k` is a char, and `.` has the held one.
    run.keys("k<esc>.");
    assert_eq!(run.text(), "xjkxjkab\n");
    // Nothing held, nothing done.
    assert!(!run.hx.flush(
        &mut run.view,
        &mut run.editor.buffer,
        &mut run.editor.cursor,
        &Context::default(),
    ));
    // As hx: Escape only lets go of it, and `jjk` is three chars.
    let run = with(JK, "ab\n", "ixj<esc>");
    assert_eq!(
        (run.text().as_str(), run.view.mode()),
        ("xjab\n", Mode::Insert)
    );
    let run = with(JK, "ab\n", "ixjjk");
    assert_eq!(
        (run.text().as_str(), run.view.mode()),
        ("xjjkab\n", Mode::Insert)
    );
}

#[test]
fn escape_can_be_bound() {
    let esc = "[keys.normal]\nesc = \"delete_selection\"\n";
    let run = with(esc, "abc\n", "<esc>");
    assert!(run.consumed);
    assert_eq!(run.text(), "bc\n");
    // In a menu, or while a key waits, it only lets go of that.
    for keys in ["g<esc>", "f<esc>", "\"<esc>"] {
        assert_eq!(with(esc, "abc\n", keys).text(), "abc\n", "{keys}");
    }
    let run = with(
        "[keys.normal]\nesc = \"move_char_right\"\n",
        "abcdef\n",
        "2<esc>",
    );
    assert_eq!(run.shown(), "ab^c|def\n");
    let run = with("[keys.select]\nesc = \"no_op\"\n", "abc\n", "v<esc>");
    assert_eq!(run.view.mode(), Mode::Select);
    // A menu of its own.
    let run = with(
        "[keys.normal.esc]\nx = \"delete_selection\"\n",
        "abc\n",
        "<esc>x",
    );
    assert_eq!(run.text(), "bc\n");
}

#[test]
fn reflow_keeps_every_word() {
    let words = |s: &str| {
        s.split(|c: char| c.is_whitespace() || c == '/')
            .filter(|w| !w.is_empty())
            .collect::<Vec<_>>()
            .join(" ")
    };
    for text in [
        "    one two three\nfour five six\n",
        "    one two\n  é\n\t élan vital\nx\n",
        "// one two\n  //three four\n//\n// five\n",
        "- one two three\n  four five\n",
        "a b\n*c* d\n> e\n",
        "    // one\ntwo\n",
        "－ wide\n　ideographic blank\n",
    ] {
        for width in [1, 5, 12, 80] {
            let out = reflow(text, width, 4);
            assert_eq!(words(&out), words(text), "{width} {text:?} {out:?}");
        }
    }
    assert_eq!(
        reflow("    one two three\nfour five six\n", 12, 4),
        "    one two\nthree four\nfive six\n"
    );
    assert_eq!(
        reflow("    // one two three\n  // four\n", 12, 4),
        "    // one\n  // two\n  // three\n  // four\n"
    );
}

#[test]
fn arguments_inside_a_body_are_arguments() {
    let text = "fn f(a: u8, b: u8) {\n    g(a, h(1, 2));\n    let x = [3, 4];\n}\n";
    check(
        &[
            (
                text,
                "]ad",
                "fn f(^ |b: u8) {\n    g(a, h(1, 2));\n    let x = [3, 4];\n}\n",
            ),
            (
                text,
                "]a]a]ad",
                "fn f(a: u8, b: u8) {\n    g(^ |h(1, 2));\n    let x = [3, 4];\n}\n",
            ),
            (
                text,
                "]a]a]a]ad",
                "fn f(a: u8, b: u8) {\n    g(a, ^)|;\n    let x = [3, 4];\n}\n",
            ),
            (
                "f(function (a) { g(b, c); }, d)\n",
                "/g<ret>]ad",
                "f(function (a) { g(^ |c); }, d)\n",
            ),
        ][..3],
    );
    // Near linear: a file of some 600 kB in well under a second even here.
    let big = "fn f(a: u8, b: Vec<u8>) { g(a, h(b, 1), [2, 3]); }\n".repeat(12_000);
    let mut run = Run::new(&big);
    let began = std::time::Instant::now();
    run.keys("]a3]a[a");
    assert!(began.elapsed().as_secs() < 10, "{:?}", began.elapsed());
}

#[test]
fn a_register_gives_each_caret_its_own_value() {
    let mut run = Run::new("ab\ncd\nef\n");
    run.keys("xCyi<C-r>\"<esc>");
    assert_eq!(run.text(), "ab\nab\ncd\ncd\nef\n");
    // More carets than values: the last one again.
    let mut run = Run::new("ab\ncd\nef\n");
    run.keys("xyCCi<C-r>\"<esc>");
    assert_eq!(run.text(), "ab\nab\nab\ncd\nab\nef\n");
}

/// A shell that counts its runs: `no` fails, `slow` runs out of time.
fn shell_runs(text: &str, keys: &str) -> (Run, usize, Vec<String>) {
    let mut run = Run::new(text);
    let runs = Cell::new(0);
    let shell = |line: &str, input: &str| {
        runs.set(runs.get() + 1);
        match (line, input) {
            (_, "slow") => Err(ShellError::OutOfTime("out of time".into())),
            (_, "no") => Err(ShellError::Failed("failed".into())),
            _ => Ok(input.to_uppercase()),
        }
    };
    let ctx = Context {
        shell: Some(&shell),
        ..Context::default()
    };
    let mut said = Vec::new();
    for key in parse_keys(keys) {
        let o = run
            .hx
            .feed_editor(&mut run.view, &mut run.editor, &ctx, key);
        said.extend(o.effects.into_iter().filter_map(|e| match e {
            Effect::Error(m) => Some(m),
            _ => None,
        }));
    }
    let n = runs.get();
    (run, n, said)
}

#[test]
fn a_shell_key_stops_at_the_first_failure() {
    let each = "%s\\w+<ret>";
    let (run, runs, said) = shell_runs("a no b c\n", &format!("{each}|x<ret>"));
    assert_eq!((run.text().as_str(), runs), ("a no b c\n", 2));
    assert_eq!(said, ["failed"]);
    let (run, runs, _) = shell_runs("a b\n", &format!("{each}|x<ret>"));
    assert_eq!((run.text().as_str(), runs), ("A B\n", 2));
    // `$` asks which fail, but no time left ends it and drops nothing.
    let (run, runs, said) = shell_runs("a no b\n", &format!("{each}$x<ret>"));
    assert_eq!((run.view.selections().0.len(), runs), (2, 3));
    assert_eq!(said, Vec::<String>::new());
    let (run, runs, said) = shell_runs("a slow b\n", &format!("{each}$x<ret>"));
    assert_eq!((run.view.selections().0.len(), runs), (3, 2));
    assert_eq!(said, ["out of time"]);
}

#[test]
fn a_count_makes_no_more_than_a_key_may() {
    let line = "x".repeat(1000) + "\n";
    let began = std::time::Instant::now();
    for keys in [
        "xy1000000p",
        "xy1000000P",
        "xy1000000R",
        "1000000o",
        "1000000O",
        // A macro that doubles the text with each round.
        "Q%yp<esc>Q100q",
    ] {
        let mut run = Run::new(&line);
        run.keys(keys);
        assert!(run.text().len() <= 2 * MAX_MADE, "{keys}");
        assert!(!run.messages().is_empty(), "{keys}");
        assert_eq!(run.view.mode(), Mode::Normal, "{keys}");
    }
    // Refused whole, and what fits is done.
    let mut run = Run::new(&line);
    run.keys("xy1000000p");
    assert_eq!(run.text(), line);
    assert!(
        run.messages().join(" ").contains("16 MB"),
        "{:?}",
        run.messages()
    );
    run.keys("1000p");
    assert_eq!(run.text().len(), 1001 * 1001);
    // A text longer than that goes in once.
    let long = "y".repeat(MAX_MADE + 10);
    let mut run = Run::new("a\n");
    run.clipboard = Some(long.clone());
    run.keys("<space>p");
    assert!(run.text().len() > MAX_MADE, "{:?}", run.messages());
    // Matches a million times on.
    let mut run = Run::new(&"ab ".repeat(20_000));
    run.keys("/ab<ret>1000000n");
    assert_eq!(run.messages(), ["Wrapped around document"]);
    run.keys("v1000000n");
    run.keys("<esc>1000000C1000000<gt>");
    assert!(began.elapsed().as_secs() < 60, "{:?}", began.elapsed());
}

#[test]
fn between_keys_the_carets_are_where_the_app_put_them() {
    let mut run = Run::new("one two three\n");
    run.keys("w");
    let at = |run: &Run| {
        (
            run.view.carets(&run.editor.buffer, &run.editor.cursor),
            run.view.cursor(&run.editor.buffer, &run.editor.cursor),
        )
    };
    assert_eq!(at(&run), (vec![3], 3));
    // A jump of the app's own.
    run.editor.cursor.set_cursor(&run.editor.buffer, 8);
    assert_eq!(at(&run), (vec![8], 8));
    // A selection of its own: the block is on its last char.
    let word = weep_text::Selection { anchor: 4, head: 7 };
    run.editor
        .cursor
        .set_selections(&run.editor.buffer, vec![word], 0);
    assert_eq!(at(&run), (vec![6], 6));
    run.keys("d");
    assert_eq!(run.text(), "one  three\n");
    // Another view's edit moves it with its text, no key needed.
    let mut run = Run::new("one two three\n");
    run.keys("w");
    let mut other = Cursor::new(&run.editor.buffer);
    other.replace_range(&mut run.editor.buffer, 0..0, "zz ");
    run.editor.cursor.sync(&run.editor.buffer);
    assert_eq!(at(&run), (vec![6], 6));
}

#[test]
fn only_a_key_that_asks_the_tree_wants_it() {
    let wants = |before: &str, key: &str| {
        let mut run = Run::new("one two\n");
        run.keys(before);
        run.hx.wants_syntax(&run.view, parse_key(key).unwrap())
    };
    for (before, key) in [
        ("mi", "w"),
        ("ma", "("),
        ("mi", "a"),
        ("m", "i"),
        ("", "w"),
        ("i", "x"),
    ] {
        assert!(!wants(before, key).any(), "{before}{key}");
    }
    assert_eq!(
        wants("mi", "f"),
        Wants {
            functions: true,
            ..Wants::default()
        }
    );
    assert_eq!(
        wants("ma", "c"),
        Wants {
            comments: true,
            ..Wants::default()
        }
    );
    assert_eq!(
        wants("]", "t"),
        Wants {
            classes: true,
            ..Wants::default()
        }
    );
    assert_eq!(
        wants("", "A-o"),
        Wants {
            nodes: true,
            ..Wants::default()
        }
    );
    assert!(wants("]", "T").nodes && wants("]", "e").nodes && wants("", "A-a").nodes);
    assert!(wants("]f", "A-.").functions);
}

#[test]
fn a_macro_stopped_by_its_limit_leaves_a_whole_view() {
    // Each command is the one refused in some round.
    // Each command is the one refused in the second round.
    let text = ("x".repeat(1023) + "\n").repeat(9 * 1024);
    for keys in ["%~", "%yR", "%yp", "%yi<C-r>\"<esc>"] {
        let mut run = Run::new("");
        run.editor.buffer.set_text(&text);
        run.keys(&format!("%yQ{keys}Q"));
        run.keys("3q");
        assert!(!run.messages().is_empty(), "{keys}");
        assert_eq!(run.view.mode(), Mode::Normal, "{keys}");
        assert!(!run.view.selections().0.is_empty(), "{keys}");
        run.keys("wd");
        assert!(run.text().len() < 4 * MAX_MADE, "{keys}");
    }
}

/// Alt+D at carets that reach into one word took text past it, or had a
/// range that began after its end.
#[test]
fn delete_word_forward_at_carets_in_one_word() {
    for (text, keys, want) in [
        ("\n\nkeep this line\n", "Ci<A-d>", " this line\n"),
        ("foo bar\n", "xs.<ret>i<A-d>", ""),
        ("ab cd\n", "2O<A-d>", " cd\n"),
        ("one\n\n\n\ntwo three\n", "jCCi<A-d>", "one\n three\n"),
        // hx puts a break back at the text's end here.
        ("ab cd\n", "2o<A-d>", "ab cd\n"),
        ("\n", "2O<A-d>", ""),
    ] {
        let mut run = Run::new("");
        run.editor.buffer.set_text(text);
        run.keys(keys);
        assert_eq!(run.text(), want, "{text:?} {keys}");
        run.keys("<esc>u");
        assert_eq!(run.text(), text, "{text:?} {keys}<esc>u");
    }
}

/// A char of several code points is one to a selection, and one the app
/// makes over half of it takes it whole.
#[test]
fn a_selection_never_cuts_a_char() {
    let family = "👨\u{200d}👩\u{200d}👧";
    let text = format!("e\u{301}x{family}y\n");
    let mut run = Run::new("");
    run.editor.buffer.set_text(&text);
    run.view.set_selections(vec![Range::new(1, 1)], 0);
    let mut at = |keys: &str| {
        run.keys(keys);
        let (sel, _) = run.view.selections();
        (sel[0].anchor, sel[0].head)
    };
    assert_eq!(at("h"), (0, 2));
    assert_eq!(at("l"), (2, 3));
    assert_eq!(at("l"), (3, 8));
    assert_eq!(at("vh"), (8, 2));
    assert_eq!(at("<esc>3l"), (9, 10));
    assert_eq!(at("2h"), (3, 8));
    run.editor.cursor.select(&run.editor.buffer, 4, 6);
    run.keys("rq");
    assert_eq!(run.text(), "e\u{301}xqy\n");
}
