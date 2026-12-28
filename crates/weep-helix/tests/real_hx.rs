//! The engine against the real Helix: each case's text and keys go to
//! `hx` in a PTY (`script`, a scratch HOME and config folder, an empty
//! config), the file is written with `:w`, and the text must be the
//! engine's. Selections cannot be read from a terminal cheaply, so the
//! cases end in an edit that shows where they were.
//!
//! Skipped with a message when `hx` or `script` is not on PATH
//! (`nix-shell -p helix` gives Helix 25.07.1, the version these were
//! checked against).

mod common;

use common::Run;
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::Duration;

fn on_path(name: &str) -> Option<PathBuf> {
    std::env::var_os("PATH").and_then(|paths| {
        std::env::split_paths(&paths)
            .map(|p| p.join(name))
            .find(|p| p.is_file())
    })
}

/// Helix's notation as the bytes a terminal sends.
fn bytes(keys: &str) -> Vec<Vec<u8>> {
    weep_helix::parse_keys(keys)
        .into_iter()
        .map(|k| {
            use weep_helix::KeyCode::*;
            let mut out = Vec::new();
            if k.alt {
                out.push(0x1b);
            }
            match k.code {
                Char(c) if k.ctrl => out.push(c as u8 & 0x1f),
                Char(c) => out.extend(c.to_string().as_bytes()),
                Esc => out.push(0x1b),
                Enter => out.push(b'\r'),
                Tab => out.push(b'\t'),
                Backspace => out.push(0x7f),
                // xterm's own form of the chord: two escapes are two keys.
                Delete if k.alt => out = b"\x1b[3;3~".to_vec(),
                Delete => out.extend(b"\x1b[3~"),
                Up => out.extend(b"\x1b[A"),
                Down => out.extend(b"\x1b[B"),
                Right => out.extend(b"\x1b[C"),
                Left => out.extend(b"\x1b[D"),
                Home => out.extend(b"\x1b[H"),
                End => out.extend(b"\x1b[F"),
                PageUp => out.extend(b"\x1b[5~"),
                PageDown => out.extend(b"\x1b[6~"),
                _ => {}
            }
            out
        })
        .collect()
}

fn real(hx: &std::path::Path, n: usize, text: &str, keys: &str) -> String {
    real_in(hx, n, None, "", text, keys)
}

/// [`real`], the file first committed with the text `base` in a git
/// repository of its own (the changes are against it).
/// `more` is put after the harness's own config.
fn real_in(
    hx: &std::path::Path,
    n: usize,
    base: Option<&str>,
    more: &str,
    text: &str,
    keys: &str,
) -> String {
    let dir = std::env::temp_dir().join(format!("weep-helix-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("home")).unwrap();
    std::fs::create_dir_all(dir.join("config")).unwrap();
    let file = dir.join("case.txt");
    let config = dir.join("config.toml");
    if let Some(base) = base {
        std::fs::write(&file, base).unwrap();
        for args in [
            &["init", "-q"][..],
            &["add", "case.txt"],
            &["commit", "-q", "-m", "base"],
        ] {
            let ok = Command::new("git")
                .args(args)
                .current_dir(&dir)
                .env("GIT_CONFIG_GLOBAL", "/dev/null")
                .env("GIT_CONFIG_NOSYSTEM", "1")
                .env("GIT_AUTHOR_NAME", "t")
                .env("GIT_AUTHOR_EMAIL", "t@example.invalid")
                .env("GIT_COMMITTER_NAME", "t")
                .env("GIT_COMMITTER_EMAIL", "t@example.invalid")
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
                .is_ok_and(|s| s.success());
            assert!(ok, "git {args:?}");
        }
    }
    std::fs::write(&file, text).unwrap();
    // Spaces, as the engine's default indent, and no popups over the text.
    std::fs::write(&config, format!("[editor]\nauto-info = false\n{more}")).unwrap();
    std::fs::write(dir.join("languages.toml"), "").unwrap();
    let line = format!(
        "stty rows 40 cols 120; {} -c {} {}",
        hx.display(),
        config.display(),
        file.display()
    );
    let mut child = Command::new("script")
        .args(["-qfec", &line, "/dev/null"])
        .env_clear()
        .env("PATH", std::env::var_os("PATH").unwrap_or_default())
        .env("TERM", "xterm-256color")
        .env("HOME", dir.join("home"))
        .env("XDG_CONFIG_HOME", dir.join("config"))
        .env("XDG_CACHE_HOME", dir.join("home"))
        .env("XDG_DATA_HOME", dir.join("home"))
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    let mut send = |b: &[u8], ms: u64| {
        let _ = stdin.write_all(b);
        let _ = stdin.flush();
        std::thread::sleep(Duration::from_millis(ms));
    };
    // The diff against git comes a moment after the file.
    std::thread::sleep(Duration::from_millis(if base.is_some() {
        2500
    } else {
        1200
    }));
    for b in bytes(keys) {
        // An Escape needs time to be told from an Alt chord's.
        let slow = b.first() == Some(&0x1b);
        send(&b, if slow { 200 } else { 60 });
    }
    send(b"\x1b", 300);
    send(b":w!\r", 300);
    send(b":q!\r", 300);
    drop(send);
    drop(stdin);
    for _ in 0..30 {
        if matches!(child.try_wait(), Ok(Some(_))) {
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    let _ = child.kill();
    let _ = child.wait();
    let out = std::fs::read_to_string(&file).unwrap_or_default();
    let _ = std::fs::remove_dir_all(&dir);
    out
}

/// The second pass (2026-12-24): the changes against git. The text
/// committed, the text in the file, and the runs of rows that differ (as
/// the app hands them to the engine: rows of the file, an empty run where
/// rows were deleted).
const GIT_BASE: &str = "l1\nl2\nl3\nl4\nl5\nl6\nl7\nl8\nl9\n";
const GIT_TEXT: &str = "l1\nX2\nl3\nl4\nn1\nn2\nl5\nl6\nl8\nl9\nend\n";
const GIT_ROWS: &[std::ops::Range<usize>] = &[1..2, 4..6, 8..8, 10..11];
const GIT_CASES: &[&str] = &[
    "]gd",
    "]g]gd",
    "]g]g]gd",
    "]g]g]g]gd",
    "]g]g]g]g]gd",
    "]Gd",
    "[Gd",
    "ge[gd",
    "ge[g[gd",
    "jmigd",
    "jmagd",
    "4jmigd",
    "2jmigd",
    "7jmigd",
    "2]gd",
    "v]gd",
    "]g[gd",
    "gemigd",
    "5j[gd",
];

#[test]
fn the_changes_keys_do_as_the_real_helix() {
    let (Some(hx), Some(_), Some(_)) = (on_path("hx"), on_path("script"), on_path("git")) else {
        eprintln!("skipped: `hx`, `script` and `git` are not all on PATH (nix-shell -p helix git)");
        return;
    };
    let results: Vec<String> = std::thread::scope(|s| {
        let handles: Vec<_> = GIT_CASES
            .iter()
            .enumerate()
            .map(|(n, keys)| {
                let hx = &hx;
                s.spawn(move || real_in(hx, 9000 + n, Some(GIT_BASE), "", GIT_TEXT, keys))
            })
            .collect();
        handles.into_iter().map(|h| h.join().unwrap()).collect()
    });
    let mut failed = Vec::new();
    for (keys, theirs) in GIT_CASES.iter().zip(results) {
        let mut run = Run::new(GIT_TEXT);
        run.changes = Some(GIT_ROWS.to_vec());
        run.keys(keys);
        run.keys("<esc>");
        let ours = run.text();
        if ours != theirs {
            failed.push(format!("{keys}\n     hx {theirs:?}\n   weep {ours:?}"));
        }
    }
    assert!(
        failed.is_empty(),
        "{} differ:\n{}",
        failed.len(),
        failed.join("\n")
    );
}

const TWELVE: &str = "0\n1\n2\n3\n4\n5\n6\n7\n8\n9\na\nb\n";
const THIRTY: &str =
    "0\n1\n2\n3\n4\n5\n6\n7\n8\n9\na\nb\nc\nd\ne\nf\ng\nh\ni\nj\nk\nl\nm\nn\no\np\nq\nr\ns\nt\n";

/// A text (its first char under the cursor) and the keys.
const CASES: &[(&str, &str)] = &[
    // Several carets delete into the same word: it goes once.
    ("\n\nkeep this line\n", "Ci<A-d>"),
    ("foobar baz qux\n", "xs[fb]<ret>i<A-d>"),
    ("foo bar\n", "xs.<ret>i<A-d>"),
    ("foo bar\n", "xs.<ret>i<A-del>"),
    ("ab cd\n", "2O<A-d>"),
    ("ab cd\n", "3O<A-d>"),
    ("one\n\n\n\ntwo three\n", "jCCi<A-d>"),
    // A case of several chars.
    ("straße x\n", "x<A-`>"),
    ("straße x\n", "x~"),
    ("ﬁn x\n", "x<A-`>"),
    ("İX x\n", "x`"),
    ("ŉ x\n", "x<A-`>"),
    ("aß b\n", "wb~d"),
    // A char of several code points is one.
    ("e\u{301}xy\n", "d"),
    ("e\u{301}xy\n", "lix"),
    ("e\u{301}xy\n", "lhd"),
    ("e\u{301}xy\n", "ax<esc>"),
    ("e\u{301}xy\n", "2ld"),
    ("e\u{301}xy\n", "vlrq"),
    ("ae\u{301}\n", "gld"),
    ("ae\u{301}", "gea-"),
    ("ae\u{301}\nbcd\n", "ljd"),
    ("xe\u{301}y\n", "fyhd"),
    ("xe\u{301}y\n", "tyd"),
    ("xe\u{301}y\n", "glTxd"),
    ("👨\u{200d}👩xy\n", "d"),
    ("👨\u{200d}👩xy\n", "lrq"),
    ("👍\u{1f3fd}xy\n", "rq"),
    ("🇫🇷🇩🇪x\n", "ld"),
    // (`xrq` over flags: hx counts one char too many.)
    ("🇫🇷🇩🇪🇫🇷x\n", "glhd"),
    ("e\u{301} one two\n", "wd"),
    ("one e\u{301} two\n", "wwbd"),
    ("e\u{301}x\ne\u{301}y\n", "Cd"),
    ("e\u{301}x\n", "ypd"),
    ("e\u{301}x\n", "<A-;>d"),
    ("e\u{301}x\n", "x<A-;>;d"),
    ("e\u{301}x\n", "se<ret>d"),
    // `:reflow` parts words at spaces alone and keeps them in a line.
    ("a\u{a0}b c\n", "x:reflow 80<ret>"),
    ("a\u{a0}b   c\td\n", "x:reflow 3<ret>"),
    ("a  b c\n", "x:reflow 80<ret>"),
    ("a\tb c\td\ne\n", "%:reflow 80<ret>"),
    ("a b  \nc\t\nd\n", "%:reflow 80<ret>"),
    ("a  b  c  d\n", "x:reflow 4<ret>"),
    ("a  b  c  d\n", "x:reflow 5<ret>"),
    ("  a  b  \n  c  d\n", "%:reflow 6<ret>"),
    ("  a  b  \n  c  d\n", "%:reflow 60<ret>"),
    ("a b c   \n", "x:reflow 60<ret>"),
    // `gw`: the labels go on the words after and before the cursor in
    // turn, nearest first, `aa`, `ab`...; the jump selects the word.
    ("aa bb cc dd ee ff\n", "gwaad"),
    ("aa bb cc dd ee ff\n", "gwabd"),
    ("aa bb cc dd ee ff\n", "gwacd"),
    ("aa bb cc dd ee ff\n", "wwgwaad"),
    ("aa bb cc dd ee ff\n", "wwgwabd"),
    ("aa bb cc dd ee ff\n", "wwgwacd"),
    ("aa bb cc dd ee ff\n", "wwgwadd"),
    ("aa bb cc dd ee ff\n", "wwgwaed"),
    ("aa bb cc dd ee ff\n", "wwgwaavld"),
    ("aa bb cc dd ee ff\n", "wwgwabvld"),
    ("aa bb cc dd ee ff\n", "4lgwaad"),
    ("aa bb cc dd ee ff\n", "4lgwabd"),
    ("aa bb cc dd ee ff\n", "3lgwabd"),
    ("aa bb cc dd ee ff\n", "wwvgwaad"),
    ("aa bb cc dd ee ff\n", "wwvgwabd"),
    ("aa bb cc dd ee ff\n", "4lvgwabd"),
    ("aa bb cc dd ee ff\n", "wwgwa<esc>d"),
    ("aa bb cc dd ee ff\n", "wwgwzd"),
    ("aa bb cc dd ee ff\n", "wwgwazd"),
    ("aa bb cc dd ee ff\n", "ww2gwaad"),
    ("aa bb cc dd ee ff\n", "gwac<C-o>d"),
    ("aa bb cc\ndd ee ff\n", "%s[a-z]+<ret>gwaad"),
    ("aa bb cc\ndd ee ff\n", "jgwabd"),
    ("aa bb cc\ndd ee ff\n", "jgwadd"),
    ("a bb c.dd (ee) f_f x1\n", "gwaad"),
    ("a bb c.dd (ee) f_f x1\n", "gwabd"),
    ("a bb c.dd (ee) f_f x1\n", "gwacd"),
    ("a bb c.dd (ee) f_f x1\n", "gwadd"),
    ("a bb c.dd (ee) f_f x1\n", "gwaed"),
    (
        "w00 w01 w02 w03 w04 w05 w06 w07 w08 w09 w10 w11 w12 w13 w14 w15 w16 w17 w18 w19 w20 w21 w22 w23 w24 w25 w26 w27 w28 w29\n",
        "gwazd",
    ),
    (
        "w00 w01 w02 w03 w04 w05 w06 w07 w08 w09 w10 w11 w12 w13 w14 w15 w16 w17 w18 w19 w20 w21 w22 w23 w24 w25 w26 w27 w28 w29\n",
        "gwbbd",
    ),
    // The search keys inside view mode, the sticky one too.
    ("one two\nthree two\nfour two\n", "z/two<ret>d"),
    ("one two\nthree two\nfour two\n", "Z/two<ret>nd"),
    ("one two\nthree two\nfour two\n", "Z/two<ret>n<esc>d"),
    ("one two\nthree two\nfour two\n", "/two<ret>ZNd"),
    ("one two\nthree two\nfour two\n", "gez?two<ret>d"),
    // Word motions select what they pass.
    ("one two three\nfour five\n", "wd"),
    ("one two three\nfour five\n", "wwd"),
    ("one two three\nfour five\n", "2wd"),
    ("one two three\nfour five\n", "ed"),
    ("one two three\nfour five\n", "eed"),
    ("one two three\nfour five\n", "wwbd"),
    ("one two three\nfour five\n", "wwwwd"),
    ("one.two three\n", "wd"),
    ("one.two three\n", "Wd"),
    ("one.two three\n", "Ed"),
    ("one two.three four\n", "wwwBd"),
    ("a  b\n\n  c d\n", "wwd"),
    ("a  b\n\n  c d\n", "wwwd"),
    // Select mode extends.
    ("one two three\nfour five\n", "vwwd"),
    ("one two three\nfour five\n", "ved"),
    ("one two three\nfour five\n", "wwvbbd"),
    ("one two three\nfour five\n", "vlld"),
    ("one two three\nfour five\n", "llvhhd"),
    ("one two three\nfour five\n", "vjd"),
    // Chars and lines.
    ("one two three\nfour five\n", "3ld"),
    ("one two three\nfour five\n", "lllhd"),
    ("abcdef\nabc\nxyz\n", "gljd"),
    ("abcdef\nabc\nxyz\n", "gljjd"),
    ("abc\nabcdef\n", "gljd"),
    ("one\ntwo\nthree\n", "jkjd"),
    ("one\ntwo\nthree\n", "glld"),
    ("one\ntwo\nthree\n", "gllld"),
    // Finds cross lines.
    ("one two\nthree four\n", "fwd"),
    ("one two\nthree four\n", "twd"),
    ("one two\nthree four\n", "frd"),
    ("one two\nthree four\n", "2fod"),
    ("one two\nthree four\n", "geglFtd"),
    ("one two\nthree four\n", "geglTtd"),
    ("one two\nthree four\n", "to<A-.>d"),
    ("one two\nthree four\n", "fo<A-.><A-.>d"),
    // Goto.
    ("one\ntwo\nthree\n", "ged"),
    ("one\ntwo\nthree\n", "gegg d"),
    ("one\ntwo\nthree\n", "2ggd"),
    ("one\ntwo\nthree\n", "3Gd"),
    ("one\ntwo\nthree\n", "Gd"),
    ("  one two\n", "gld"),
    ("  one two\n", "glghd"),
    ("  one two\n", "gsd"),
    ("  one two\n", "vgld"),
    ("  one two\n", "4g|d"),
    // Lines.
    ("one\ntwo\nthree\n", "xd"),
    ("one\ntwo\nthree\n", "xxd"),
    ("one\ntwo\nthree\n", "2xd"),
    ("one\ntwo\nthree\n", "jxxd"),
    ("one\ntwo\nthree\n", "lXd"),
    ("one\ntwo\nthree\n", "lvjXd"),
    ("one\ntwo\nthree\n", "lvjj<A-x>d"),
    ("one\ntwo\nthree\n", "%d"),
    // Changes.
    ("one two\n", "wcX<esc>"),
    ("one\ntwo\n", "xcX<esc>"),
    ("one\ntwo\n", "xyp"),
    ("one\ntwo\n", "xyP"),
    ("one\ntwo\n", "xyjp"),
    ("one two\n", "wyp"),
    ("one two\n", "wyP"),
    ("one two\n", "wy3p"),
    ("one two\n", "wywR"),
    ("one two\n", "wdp"),
    ("one two\n", "w<A-d>wyP"),
    ("one two\n", "wrx"),
    ("one two\n", "w~"),
    ("one two\n", "w~`"),
    ("one two\n", "w<A-`>"),
    ("one two\n", "iX<esc>d"),
    ("one two\n", "aX<esc>d"),
    ("one two\n", "wiX<esc>d"),
    ("one two\n", "waX<esc>d"),
    ("one two\n", "wIX<esc>d"),
    ("one two\n", "AX<esc>d"),
    ("  one\ntwo\n", "IX<esc>d"),
    ("  one\ntwo\n", "oX<esc>"),
    ("  one\ntwo\n", "OX<esc>"),
    ("one\ntwo\n", "2oX<esc>"),
    ("one\ntwo\n", "oX<esc>u"),
    ("one\ntwo\n", "xdu"),
    ("one\ntwo\n", "xduU"),
    ("one two\n", "wdwdu"),
    ("one two\n", "iab<esc>u"),
    ("one two\n", "wc<esc>p"),
    ("one two\n", "\"ayw\"ap"),
    ("one two\n", "wyw\"_dP"),
    ("  one\n", ">"),
    ("  one\ntwo\n", "x>"),
    ("  one\n    two\nthree\n", "%<lt>"),
    ("one\n  two\nthree\n", "J"),
    ("one\n  two\nthree\n", "xxJ"),
    ("one\n  two\nthree\n", "%J"),
    ("one\n\nthree\n", "J"),
    ("one\n  two\nthree\n", "<A-J>d"),
    ("a 9 b\n", "wl<C-a>"),
    ("a 9 b\n", "w<C-a>"),
    ("a 9 b\n", "wl5<C-x>"),
    // Selections.
    ("one two one\n", "%sone<ret>cX<esc>"),
    ("one two one\n", "%so<ret>d"),
    ("one two one\n", "%s\\w+<ret>ms("),
    ("one two one\n", "xS <ret>d"),
    ("one two one\n", "xS <ret><A-,>d"),
    (" one two\n", "xS <ret>iX<esc>"),
    ("one\ntwo\nthree\n", "%<A-s>iX<esc>"),
    ("one\ntwo\nthree\n", "%<A-s>aX<esc>"),
    ("one\ntwo\nthree\n", "%<A-s>Ktw<ret>d"),
    ("one\ntwo\nthree\n", "%<A-s><A-K>tw<ret>d"),
    ("one\ntwo\nthree\n", "%<A-s><A-minus>d"),
    ("one two three\n", "wvw;d"),
    ("one two three\n", "wvw<A-;>;d"),
    ("one two three\n", "wb<A-:>;d"),
    ("abcd\nabc\nabcde\n", "lllCd"),
    ("abcd\nab\nabcde\n", "lllCd"),
    ("abcd\nabc\nabcde\n", "C,d"),
    ("abcd\nabc\nabcde\n", "CC<A-,>d"),
    ("abcd\nabc\nabcde\n", "ge<A-C>d"),
    ("abcd\nabc\nabcde\n", "2Cd"),
    ("ab cd\nab cd\n", "wCd"),
    ("one two three\n", "%s\\w+<ret>)d"),
    ("one two three\n", "%s\\w+<ret>(,d"),
    ("one two three\n", "%s\\w+<ret><A-)>"),
    ("one two three\n", "%s\\w+<ret><A-(>"),
    ("  one  \n", "x_d"),
    ("a b\nccc d\n", "%s\\w+<ret>&"),
    ("one two\nthree\n", "%s\\w+<ret><A-_>d"),
    // Match mode.
    ("a (b c) d\n", "wmmd"),
    ("a (b c) d\n", "wlmmd"),
    ("a (b c) d\n", "wlmmmmd"),
    ("a (b [c] d) e\n", "wwwmi(d"),
    ("a (b [c] d) e\n", "wwwma(d"),
    ("a (b [c] d) e\n", "wwwmi[d"),
    ("a (b [c] d) e\n", "wwwlmimd"),
    ("a (b [c] d) e\n", "wwwlmamd"),
    ("a \"b c\" d\n", "wlmi\"d"),
    ("a \"b c\" d\n", "wlma\"d"),
    ("one two three\n", "wmiwd"),
    ("one two three\n", "wmawd"),
    ("one two three\n", "wlmiwd"),
    ("a\nb\n\nc\nd\n", "mipd"),
    ("a\nb\n\nc\nd\n", "mapd"),
    ("one two\n", "wms("),
    ("one two\n", "wms)"),
    ("one two\n", "wms\"d"),
    ("(one) two\n", "lmd("),
    ("(one) two\n", "lmr([d"),
    ("(a [b] c)\n", "wwlmdm"),
    ("(a [b] c)\n", "wwl2md("),
    // Search.
    ("foo bar foo baz foo\n", "/foo<ret>d"),
    ("foo bar foo baz foo\n", "/foo<ret>nd"),
    ("foo bar foo baz foo\n", "/foo<ret>nnd"),
    ("foo bar foo baz foo\n", "/foo<ret>Nd"),
    ("foo bar foo baz foo\n", "?foo<ret>d"),
    ("foo bar foo baz foo\n", "/ba.<ret>vnd"),
    ("foo bar foo baz foo\n", "miw*nd"),
    ("foo bar foo baz foo\n", "miw*vnnd"),
    ("Foo foo FOO\n", "/foo<ret>d"),
    ("Foo foo FOO\n", "/FOO<ret>d"),
    // Paragraphs and blank lines.
    ("a\nb\n\nc\nd\n\ne\n", "]pd"),
    ("a\nb\n\nc\nd\n\ne\n", "]p]pd"),
    ("a\nb\n\nc\nd\n\ne\n", "ge[pd"),
    ("a\nb\n\nc\nd\n\ne\n", "ge[p[pd"),
    ("a\nb\n", "]<space>"),
    ("a\nb\n", "[<space>"),
    ("a\nb\n", "]<space>d"),
    // Macros and registers.
    ("one two three four\n", "Qwd<esc>Qq"),
    ("one two three four\n", "QiX<esc>wQ2q"),
    ("one two\n", "iab<esc>w."),
    // Insert mode's keys.
    ("one two\n", "wwiab<C-w>X<esc>"),
    ("one two\n", "A three<C-u>X<esc>"),
    ("one two\n", "li<C-k>X<esc>"),
    ("one two\n", "wi<C-d>X<esc>"),
    ("one two\n", "wi<backspace>X<esc>"),
    ("one two\n", "wi<ret>X<esc>"),
    ("one two\n", "wiX<left>Y<right>Z<esc>"),
    // More than one selection through the changes.
    ("ab\ncd\nef\n", "CCiX<esc>"),
    ("ab\ncd\nef\n", "CCaX<esc>"),
    ("ab\ncd\nef\n", "CCAX<esc>"),
    ("ab\ncd\nef\n", "CCIX<esc>"),
    ("ab\ncd\nef\n", "CCoX<esc>"),
    ("ab\ncd\nef\n", "CCOX<esc>"),
    ("ab\ncd\nef\n", "CCcX<esc>"),
    ("ab\ncd\nef\n", "CCxd"),
    ("ab\ncd\nef\n", "CCrx"),
    ("ab\ncd\nef\n", "Cyp"),
    ("a b c\n", "%s\\w<ret>yp"),
    ("a b c\n", "%s\\w<ret>yP"),
    ("a b c\n", "%s\\w<ret>y,p"),
    ("a b c\n", "wy%s\\w<ret>p"),
    ("a b c\n", "%s\\w<ret>ygeR"),
    ("a b c\n", "%s\\w<ret>d"),
    ("a b c\n", "%s\\w<ret>dp"),
    ("ab\ncd\n", "Cvld"),
    // Undo takes an insert whole.
    ("ab\n", "iX<esc>iY<esc>u"),
    ("ab\n", "oX<ret>Y<esc>u"),
    ("ab\n", "oX<ret>Y<esc>uU"),
    ("ab\n", "cX<esc>u"),
    // Select mode.
    ("one two three\n", "vwvwd"),
    ("one two\n", "vwyp"),
    ("one\ntwo\nthree\n", "vjxd"),
    ("one two three\n", "vfed"),
    ("one two three\n", "vtwd"),
    ("one\ntwo\nthree\n", "vged"),
    ("one\ntwo\nthree\n", "gevggd"),
    ("  one two\n", "glvghd"),
    ("  one two\n", "glvgsd"),
    ("one two\n", "v;d"),
    ("one two\n", "wv<esc>ld"),
    ("one\ntwo\n", "x;d"),
    // Counts.
    ("a\nb\nc\nd\n", "3J"),
    ("  a\nb\n", "j2>"),
    ("  a\nb\nc\n", "jxx2>"),
    ("one two\n", "lr<ret>"),
    ("a b\n", "wR"),
    ("  a\n", "A<ret>b<esc>"),
    ("one two three\n", "wi<A-d>X<esc>"),
    // Search again.
    ("foo foo\n", "/foo<ret>d"),
    ("foo\n", "/foo<ret>d"),
    ("one two\n", "/zzz<ret>d"),
    ("one two\n", "/tw<esc>d"),
    ("one two one\n", "%sone<esc>d"),
    ("one\ntwo\n", "xdp"),
    ("one\ntwo\n", "xdP"),
    // The shell.
    ("one two\n", "w|tr a-z A-Z<ret>"),
    ("one two\n", "w!echo hi<ret>"),
    ("one two\n", "w<A-!>echo hi<ret>"),
    ("one\ntwo\n", "%<A-s>$grep -q w<ret>d"),
    ("one\ntwo\n", "%<A-s>:pipe tr a-z A-Z<ret>"),
    ("one two\n", "w<A-|>cat<ret>d"),
    // The command line.
    ("c\nb\na\n", "%<A-s>:sort<ret>"),
    ("one\ntwo\nthree\n", ":3<ret>d"),
    ("one\ntwo\nthree\n", ":goto 2<ret>d"),
    // The fixes of 2026-12-24. `.` is the command again, not its count.
    ("one\ntwo\n", "2oadd<esc>."),
    ("one\ntwo\n", "2oadd<esc>3."),
    ("ab\ncd\n", "3iX<esc>."),
    ("abc\ndef\n", "2cX<esc>j."),
    ("ab\ncd\n", "5i<ret>x<esc>."),
    ("abc\ndef\n", "y\"_cX<esc>j.p"),
    ("one two\nthree\n", "iab<C-w>c<esc>j."),
    ("abc\ndef\n", "QiX<esc>QoY<esc>qj."),
    ("one\n", "2oa<esc>u"),
    ("one\n", "2oa<esc>.u"),
    // A register at several carets.
    ("ab\ncd\nef\n", "Cyi<C-r>\"<esc>"),
    ("ab\ncd\nef\n", "xCyi<C-r>\"<esc>"),
    ("ab\ncd\nef\n", "CCy,i<C-r>\"<esc>"),
    ("ab\ncd\nef\n", "xyCCi<C-r>\"<esc>"),
    ("abc def\n", "wi<C-r>.<esc>"),
    ("abc def\n", "wixy<C-r>.<esc>"),
    ("abc def\n", "wa<C-r>.<esc>"),
    ("ab\ncd\nef\n", "CCi<C-r>#<esc>"),
    // Counts over matches.
    ("ab ab ab ab\n", "/ab<ret>5nd"),
    ("ab ab ab ab\n", "/ab<ret>2Nd"),
    ("ab ab ab ab\n", "/ab<ret>7Nd"),
    ("ab ab ab ab\n", "/ab<ret>v2nd"),
    ("ab ab ab ab\n", "/ab<ret>v9nd"),
    ("ab ab ab ab\n", "/ab<ret>v5n,d"),
    ("ab ab ab ab\n", "/ab<ret>vn,6nd"),
    ("ab ab ab ab\n", "/ab<ret>v2Nd"),
    // The jumplist through edits.
    ("0\n1\n2\n3\n4\n5\n", "3j<C-s>ggOnew<esc>jj<C-o>x<esc>d"),
    ("0\n1\n2\n3\n4\n5\n", "3j<C-s>gg2xd<C-o>xd"),
    // The window's rows of a text shorter than it.
    (TWELVE, "gtd"),
    (TWELVE, "gcd"),
    (TWELVE, "gbd"),
    (TWELVE, "3gtd"),
    (TWELVE, "3gbd"),
    (TWELVE, "20gtd"),
    (TWELVE, "20gbd"),
    (TWELVE, "gevgtd"),
    (THIRTY, "gtd"),
    (THIRTY, "gcd"),
    (THIRTY, "gbd"),
    (THIRTY, "3gbd"),
    (THIRTY, "40gtd"),
    // Selections of several rows copied up.
    ("a\nb\nc\nd\ne\n", "jjvj<A-C>d"),
    ("a\nb\nc\nd\ne\n", "vj<A-C>d"),
    ("ab\nab\nab\n", "vjl<A-C>iX<esc>"),
    ("a\nb\nc\nd\ne\n", "jvj<A-C>d"),
    ("a\nb\nc\nd\ne\n", "jvjj<A-C>d"),
    ("a\nb\nc\nd\ne\n", "3jvj5<A-C>d"),
    // `g.` after typing and after an edit.
    ("a\nb\nc\nd\ne\n", "jiXY<esc>ggg.d"),
    ("a\nb\nc\nd\ne\n", "jaXY<esc>ggg.d"),
    ("abc\nbcd\nc\nd\ne\n", "jldggg.d"),
    ("abc\nbcd\nc\nd\ne\n", "jxygg4jpggg.d"),
    ("0\n1\n2\n3\n4\n", "3jrXggg.d"),
    ("ab\ncd\nef\n", "CrXG4jggg.d"),
    ("ab\ncd\nef\n", "CiXY<esc>ggg.d"),
    ("ab\ncd\nef\n", "CC<A-,>iXY<esc>ggg.d"),
    ("ab\ncd\nef\n", "%<A-s>yjp:1<ret>g.d"),
    ("ab\ncd\nef\n", "%<A-s>)iXY<esc>:1<ret>g.d"),
    ("ab\ncd\nef\n", "%<A-s>)rX:1<ret>g.d"),
    ("ab\ncd\nef\n", "jwdgeg.d"),
    // Selections that touch are one for `a`, and each opens a line.
    ("ab c\nd\n", "%s\\w<ret>aY<esc>"),
    ("ab c\nd\n", "%s\\w<ret>aY<esc>d"),
    ("ab c\nd\n", "%s\\w<ret>oY<esc>"),
    ("ab c\nd\n", "%s\\w<ret>OY<esc>"),
    // Whole lines changed keep a line of their indent.
    ("  one\n  two\nthree\n", "xcY<esc>"),
    ("  one\n  two\n  three\n", "%<A-s>xcY<esc>"),
    ("  one\n  two\n  three\n  four\n", "CxcY<esc>"),
    ("  one\n  two\n  three\n  four\n", "jjCxcY<esc>"),
    ("  one\n  two\n  three\n", "Cxcz<esc>u"),
    // Text of lines indented unlike each other.
    ("    one two three\nfour five six\n", "%:reflow 12<ret>"),
    ("    one two three\n  four five six\n", "%:reflow 12<ret>"),
    ("one two three\n    four five\n", "%:reflow 12<ret>"),
];

/// Keys bound otherwise: the config, the text, the keys.
const JK: &str = "[keys.insert]\nj = { k = \"normal_mode\" }\n";
const ESC_D: &str = "[keys.normal]\nesc = \"delete_selection\"\n";
const ESC_L: &str = "[keys.normal]\nesc = \"move_char_right\"\n";
const Q_SEQ: &str = "[keys.normal]\nC-q = [\"move_char_right\", \"insert_mode\"]\n";
const CONFIG_CASES: &[(&str, &str, &str)] = &[
    (JK, "ab\n", "ifoo jk."),
    (JK, "ab\ncd\n", "ixjy<esc>j."),
    (JK, "ab\n", "ixjjk<esc>"),
    (JK, "ab\n", "ixj<esc>y<esc>"),
    (JK, "ab\n", "ixj<esc><esc>."),
    (JK, "ab\n", "ixj<left>y<esc>"),
    (JK, "ab\n", "ixj<backspace>y<esc>"),
    (JK, "ab\n", "ixj<ret>y<esc>"),
    (JK, "ab\n", "ixjzkj<ret>k<esc>."),
    (ESC_D, "abcdef\n", "<esc>l"),
    (ESC_D, "abcdef\n", "g<esc>l"),
    (ESC_D, "abcdef\n", "f<esc>l"),
    (ESC_L, "abcdef\n", "2<esc>rX"),
    (ESC_L, "abcdef\n", "<esc>rX"),
    ("[keys.select]\nesc = \"no_op\"\n", "abcdef\n", "v<esc>ld"),
    (Q_SEQ, "abc\ndef\n", "<C-q>x<esc>j."),
];

#[test]
fn a_config_does_as_the_real_helix() {
    let (Some(hx), Some(_)) = (on_path("hx"), on_path("script")) else {
        eprintln!("skipped: `hx` and `script` are not both on PATH (nix-shell -p helix)");
        return;
    };
    let results: Vec<String> = std::thread::scope(|s| {
        let handles: Vec<_> = CONFIG_CASES
            .iter()
            .enumerate()
            .map(|(n, (config, text, keys))| {
                let hx = &hx;
                s.spawn(move || real_in(hx, 8000 + n, None, config, text, keys))
            })
            .collect();
        handles.into_iter().map(|h| h.join().unwrap()).collect()
    });
    let mut failed = Vec::new();
    for ((config, text, keys), theirs) in CONFIG_CASES.iter().zip(results) {
        let mut run = Run::new(text);
        assert_eq!(run.hx.load_config(config, true), Vec::<String>::new());
        run.keys(keys);
        // As the harness ends each case.
        run.keys("<esc>");
        if run.text() != theirs {
            failed.push(format!(
                "{config}{text:?} {keys}\n     hx {theirs:?}\n   weep {:?}",
                run.text()
            ));
        }
    }
    assert!(failed.is_empty(), "differ:\n{}", failed.join("\n"));
}

#[test]
fn the_engine_does_as_the_real_helix() {
    let (Some(hx), Some(_)) = (on_path("hx"), on_path("script")) else {
        eprintln!("skipped: `hx` and `script` are not both on PATH (nix-shell -p helix)");
        return;
    };
    let only = std::env::var("WEEP_HX_CASE").ok();
    let cases: Vec<(usize, &(&str, &str))> = CASES
        .iter()
        .enumerate()
        .filter(|(_, (_, k))| only.as_deref().is_none_or(|o| *k == o))
        .collect();
    let mut failed = Vec::new();
    for chunk in cases.chunks(24) {
        let results: Vec<(usize, String)> = std::thread::scope(|s| {
            let handles: Vec<_> = chunk
                .iter()
                .map(|(n, (text, keys))| {
                    let hx = &hx;
                    s.spawn(move || (*n, real(hx, *n, text, keys)))
                })
                .collect();
            handles.into_iter().map(|h| h.join().unwrap()).collect()
        });
        for (n, theirs) in results {
            let (text, keys) = CASES[n];
            let mut run = Run::new(text);
            // Helix reads a file's indent from its text: these have two spaces.
            run.editor.buffer.set_indent(weep_text::Indent::spaces(2));
            run.keys(keys);
            run.keys("<esc>");
            let mut ours = run.text();
            // Helix writes a final line break where the text has none.
            if !ours.is_empty() && !ours.ends_with('\n') {
                ours.push('\n');
            }
            if ours != theirs {
                failed.push(format!(
                    "{text:?} {keys}\n     hx {theirs:?}\n   weep {ours:?}"
                ));
            }
        }
    }
    assert!(
        failed.is_empty(),
        "{} of {} differ:\n{}",
        failed.len(),
        cases.len(),
        failed.join("\n")
    );
}

/// The row after a final line break, which Helix shows and goes to. Each
/// text, each way to be there or beside it, and each edit that shows where
/// the selection then is. Helix is told to write no final line break of
/// its own, which would hide what was done to the last row. The first four
/// edits by default (about a minute), all with `WEEP_HX_ALL=1`.
const LAST_ROW_CONFIG: &str = "insert-final-newline = false\n";
const LAST_ROW_ENDS: &[&str] = &[
    "d",
    "iX<esc>",
    "aY<esc>",
    "oX<esc>",
    "aY<esc>d",
    "cZ<esc>",
    "OX<esc>",
    "yp",
    "yP",
    "y<esc>ggP",
];
const LAST_ROW_WAYS: &[&str] = &[
    // `j`, `k` and counts.
    "jj",
    "jjj",
    "9j",
    "jjk",
    "9j2k",
    "jjl",
    "jjh",
    "jlljk",
    "jlljkk",
    "jgj",
    "jgjgj",
    "jgjgk",
    // Goto.
    "G",
    "3G",
    "9G",
    "2G",
    "ge",
    "gej",
    "gek",
    "jjge",
    "jjgl",
    "jjgh",
    "jjgs",
    "jj5g|",
    "jjgt",
    "gb",
    "jjgb",
    "gc",
    "jjgg",
    ":3<ret>",
    ":9<ret>",
    "jj<end>",
    "jj<home>",
    // Words, finds, matches.
    "jjw",
    "jje",
    "jjb",
    "jjB",
    "jjW",
    "jw",
    "jww",
    "jwb",
    "je",
    "jjfo",
    "jjFo",
    "jjTo",
    "jjmm",
    "jjmiw",
    "jjmip",
    "jjmap",
    "jmip",
    "jmap",
    // Lines.
    "jjx",
    "jjX",
    "jjxx",
    "jjxX",
    "jx",
    "jxx",
    "jxX",
    "j2x",
    "j9x",
    "9x",
    "j2X",
    "jj2X",
    "jjXX",
    "jj<A-x>",
    "jjxj",
    "jjxk",
    "jxj",
    "jxk",
    "jxjk",
    // The whole text.
    "%",
    "%j",
    "%k",
    "%;",
    "%l",
    "%h",
    "%x",
    "%X",
    "%xx",
    "%<A-;>",
    "%<A-;>j",
    "%<A-;>k",
    "%<A-x>",
    "%<A-s>",
    "%_",
    "jj%",
    "%w",
    "%b",
    "%gl",
    "%gh",
    "%<A-:>",
    // Select mode.
    "jvj",
    "jvjj",
    "jvjk",
    "jjvk",
    "jjvkk",
    "jjvh",
    "jjvgg",
    "jvge",
    "jjvge",
    "vG",
    "v9j",
    "jjvx",
    "jjvw",
    "jjvb",
    "jvjx",
    "jvjd",
    "v9jk",
    "v9jh",
    "jjvkj",
    "jvglj",
    "jvglgh",
    "jjvgl",
    "jjv<esc>",
    // More selections.
    "C",
    "CC",
    "9C",
    "jC",
    "jj<A-C>",
    "jj2<A-C>",
    "jjC",
    "jlC",
    "%s$<ret>",
    "%s\\n<ret>",
    "%S\\n<ret>",
    "jj;",
    "jj<A-;>",
    "jj_",
    // Search and labels.
    "jj/o<ret>",
    "jj?o<ret>",
    "jjgwaa",
    "jj*",
    "/two\\n<ret>j",
    // Paragraphs, pages, the view.
    "]p",
    "]p]p",
    "jj[p",
    "jj]p",
    "<C-f>",
    "<C-d>",
    "jj<C-u>",
    "jj<C-b>",
    "<C-d>k",
    "jjzj",
    "jjzk",
    // Edits there.
    "jjoA<esc>",
    "jjOA<esc>",
    "jjiA<esc>",
    "jjaA<esc>",
    "jjIA<esc>",
    "jjAA<esc>",
    "jjcA<esc>",
    "jjd",
    "jjdk",
    "jjr*",
    "jjJ",
    "jJ",
    "xJ",
    "jj~",
    "jj><lt>",
    "jj]<space>",
    "jj[<space>",
    "jj]<space>j",
    "jj<C-a>",
    "jjms(",
    "ymj",
    "xyjjp",
    "xyjjP",
    "wyjjp",
    "wyjjP",
    "wyjjR",
    "xyjjR",
    "jj3oA<esc>",
    "jj!echo hi<ret>",
    "jj<A-!>echo hi<ret>",
    "jji<ret><esc>",
    "jji<ret>a<esc>",
    "jji<backspace><esc>",
    "jjiA<esc>u",
    "jjdu",
    "jxd",
    "jxdj",
    "xxd",
    "%du",
    "%dj",
    "jxdu",
    "jxdp",
    "xdjjp",
    "jjiab<C-w><esc>",
    "jji<up><esc>",
    "ji<down><esc>",
    "jja<down><esc>",
    // At the edges of the rules above.
    "jvgj",
    "v<C-d>",
    "v<C-f>",
    "jvlllll",
    "vllllllllll",
    "%s^<ret>",
    "%sx*<ret>",
    "gl<A-C>",
    "CC~",
    "CC]<space>",
    "CC[<space>",
    "CCJ",
    "CCr*",
    "CCy",
    "CCd",
    "CCms(",
    "jvjJ",
    "jyjjR",
    "jlvj<A-C>",
    "jxaZ<esc>u",
    "jxaZ<esc>.",
    // The jumplist.
    "jj<C-s>gg<C-o>",
    "jjgg<C-o>",
    "gggegg<C-o>",
    "jj:1<ret><C-o>",
    "jjiA<esc>ggg.",
];
/// Texts whose last row is another, each with fewer ways.
const LAST_ROW_TEXTS: &[&str] = &[
    "",
    "\n",
    "one",
    "one\ntwo",
    "one\n\n",
    "one\n\ntwo\n\n\n",
    "  one\n  two\n",
    "(\n  a\n)\n",
];
const LAST_ROW_FEW: &[&str] = &[
    "",
    "j",
    "jj",
    "jjj",
    "jjk",
    "9j",
    "G",
    "9G",
    "ge",
    "gej",
    "jjgl",
    "jjgh",
    "jjgs",
    "%",
    "%j",
    "x",
    "xx",
    "9x",
    "X",
    "jx",
    "jjx",
    "jjX",
    "jjxx",
    "jj<A-x>",
    "vj",
    "v9j",
    "jjvk",
    "C",
    "jC",
    "jjJ",
    "jjd",
    "jjmip",
    "jjmap",
    "jjb",
    "jjw",
    "jjr*",
    "jjoA<esc>",
    "jjOA<esc>",
    "jjiA<esc>",
    "jjaA<esc>",
    "xyjjp",
    "wyjjp",
    "wyjjP",
    "jj]<space>",
    "jj[<space>",
    "jj>",
    "%<A-s>",
    "jjIA<esc>",
    "jjAA<esc>",
    "xd",
    "%d",
    "jxd",
];

#[test]
fn the_empty_last_row_is_as_the_real_helixs() {
    let (Some(hx), Some(_)) = (on_path("hx"), on_path("script")) else {
        eprintln!("skipped: `hx` and `script` are not both on PATH (nix-shell -p helix)");
        return;
    };
    let mut cases: Vec<(&str, String)> = Vec::new();
    let ends = match std::env::var_os("WEEP_HX_ALL") {
        Some(_) => LAST_ROW_ENDS,
        None => &LAST_ROW_ENDS[..4],
    };
    for end in ends {
        for way in LAST_ROW_WAYS {
            cases.push(("one\ntwo\n", format!("{way}{end}")));
        }
        for text in LAST_ROW_TEXTS {
            for way in LAST_ROW_FEW {
                cases.push((text, format!("{way}{end}")));
            }
        }
    }
    // Where WEEP goes its own way: a line pasted after a last line without a
    // line break is a line of its own, not joined to it; the indent of a line
    // changed is its own, not the next one's; and Helix indents by a tab
    // where the text shows no indent (the harness's engine has two spaces).
    cases.retain(|(text, keys)| {
        !(*text == "one\ntwo" && keys.starts_with("xyjjp")
            || *text == "(\n  a\n)\n" && matches!(&keys[..], "xcZ<esc>" | "XcZ<esc>" | "jxcZ<esc>")
            || keys.starts_with("jj>") && !keys.starts_with("jj><") && !text.contains("  "))
    });
    if let Ok(only) = std::env::var("WEEP_HX_CASE") {
        cases.retain(|(_, keys)| *keys == only);
    }
    let total = cases.len();
    let next = std::sync::atomic::AtomicUsize::new(0);
    let failed = std::sync::Mutex::new(Vec::new());
    std::thread::scope(|s| {
        for _ in 0..100 {
            s.spawn(|| loop {
                let n = next.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                let Some((text, keys)) = cases.get(n) else {
                    return;
                };
                let theirs = real_in(&hx, 20_000 + n, None, LAST_ROW_CONFIG, text, keys);
                let mut run = Run::new(text);
                run.editor.buffer.set_indent(weep_text::Indent::spaces(2));
                run.keys(keys);
                run.keys("<esc>");
                let ours = run.text();
                if ours != theirs {
                    let line = format!("{text:?} {keys}\n     hx {theirs:?}\n   weep {ours:?}");
                    failed.lock().unwrap().push((n, line));
                }
            });
        }
    });
    let mut failed = failed.into_inner().unwrap();
    failed.sort();
    let lines: Vec<String> = failed.into_iter().map(|(_, l)| l).collect();
    assert!(
        lines.is_empty(),
        "{} of {total} differ:\n{}",
        lines.len(),
        lines.join("\n")
    );
}
