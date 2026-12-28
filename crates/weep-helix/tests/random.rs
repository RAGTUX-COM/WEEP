//! Random keys on texts chosen to be awkward (several code points to a
//! char, `\r`, no final break, wide and case-changing letters): nothing
//! panics, the selections stay apart and inside the text, `u` goes back to
//! the text there was and `U` returns. The rounds are bounded and the seed
//! fixed; `WEEP_HX_ROUNDS` and `WEEP_HX_SEED` set others for a longer look.

mod common;

use common::Run;
use std::panic::{catch_unwind, AssertUnwindSafe};
use weep_helix::{Mode, Range};
use weep_text::{Cursor, TextEditor};

/// The keys, a word each. A word can be taken apart: `"`, `<C-w>` and `gw`
/// before it eat its first key or two, and the rest is typed as commands.
/// So no word but `u` itself has a `u` that could be left to undo (`$true`
/// had: `"`, `$true<ret>` is an undo, and no `U` returns from it later).
const KEYS: &str = r##"
    h j k l w b e W B E fé tn FX Tb r1 ré r🥲 r<ret> R ~ ` i a I A o O . u U
    y p P > < d c C s S K / ? n N * ; , ( ) % x X J & _ v G gg ge gl gh gs gj
    gk g. gw mm mi( ma( miw maw mip map mia maa mim mam ms( ms" md( mdm mr([
    mr"' Q q " 1 2 3 9 # é 🥲 é <esc> <esc> <esc> <ret> <ret>
    <backspace> <up> <down> <left> <right> <home> <end> <del> <tab>
    <A-.> <A-s> <A-minus> <A-_> <A-;> <A-:> <A-,> <A-C> <A-(> <A-)> <A-x>
    <A-J> <A-K> <A-e> <A-b> <A-c> <A-d> <A-`> <A-*> <C-a> <C-x> <C-o> <C-i>
    <C-s> <C-r> <C-w> <C-u> <C-k> <C-d> <C-f> <C-b> ]p [p ]a [a ]g [g mig
    ]<space> [<space> s.<ret> s\w+<ret> s$<ret> s^<ret> S\s<ret> Sx*<ret>
    K\w<ret> :sort<ret> :rsort<ret> :reflow<ret> :reflow<space>5<ret>
    :yank-join<ret> :clipboard-yank<ret> :clipboard-paste-after<ret>
    :clipboard-paste-replace<ret> :goto<space>3<ret> :3<ret> <space>y
    <space>p <space>P <space>R "%p "#p ".p "ay "ap "aR "_d iab<esc> aé🥲<esc>
    o<ret>x<esc> O<tab>q<esc> cz<esc> iq<C-w><esc> iq<C-u><esc> i<C-r>"<esc>
    A<backspace><esc> i<del><del><esc> Ci<A-d><esc> 2O<A-d><esc> |cat<ret>
    !echo<space>x<ret> $:<ret> <A-!>printf<space>é<ret>
"##;

const TEXTS: &[&str] = &[
    "",
    "\n",
    "é",
    "\r\n",
    "a\r\nbé🥲\r\n",
    "one\r\n\r\n  two (three, four)\r\n\tx = [1, 2]",
    "z\u{301}e\u{301} 👨\u{200d}👩\u{200d}👧 (é, 🥲)\n\n\n",
    "日本 語、x\u{2028}y\u{85}z\n",
    "ß İ ǆ ŉ ﬁ\n\"é\" 'q' {a(b)}\n",
    "    élan   \n\t12 0x1f -9 099\n\n\n",
    "a\rb\r\nc\n\rd",
    "// é a b\n// 🥲 c\nxy\n",
    "🇫🇷🇩🇪x \u{301}y 👍\u{1f3fd}\u{301}\n\u{301}a\n",
];

/// Past this a text is not grown any more.
const LONG: usize = 20_000;

struct Rng(u64);

impl Rng {
    fn new(round: u64) -> Rng {
        let seed = from_env("WEEP_HX_SEED", 77) + round;
        let mut rng = Rng(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1);
        rng.below(2);
        rng
    }

    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n as u64) as usize
    }

    fn pick<'a>(&mut self, from: &[&'a str]) -> &'a str {
        from[self.below(from.len())]
    }
}

fn from_env(name: &str, or: u64) -> u64 {
    let set = std::env::var(name).ok();
    set.and_then(|v| v.parse().ok()).unwrap_or(or)
}

fn start(text: &str) -> Run {
    let mut run = Run::new("");
    run.editor = TextEditor::new(text);
    let first = run.editor.buffer.len_chars().min(1);
    run.view.set_selections(vec![Range::new(0, first)], 0);
    run
}

fn len(run: &Run) -> usize {
    run.editor.buffer.len_chars()
}

/// The selections in text order, apart and inside the text; the carets too.
fn check(run: &Run) -> Result<(), String> {
    let len = len(run);
    let (sel, primary) = run.view.selections();
    if run.view.mode() != Mode::Insert {
        if primary >= sel.len() {
            return Err(format!("primary {primary} of {}", sel.len()));
        }
        if let Some(r) = sel.iter().find(|r| r.to() > len) {
            return Err(format!("{r:?} past {len}"));
        }
        if let Some(two) = sel.windows(2).find(|w| w[0].to() > w[1].from()) {
            return Err(format!("not apart: {two:?}"));
        }
    }
    let carets = run.editor.selections();
    match carets.iter().find(|s| s.head.max(s.anchor) > len) {
        Some(s) => Err(format!("caret {s:?} past {len}")),
        None => Ok(()),
    }
}

/// `f`, a panic in it as an error.
fn no_panic(f: impl FnOnce() -> Result<(), String>) -> Result<(), String> {
    catch_unwind(AssertUnwindSafe(f)).unwrap_or_else(|e| {
        let text = e.downcast_ref::<String>().cloned();
        let text = text.or_else(|| e.downcast_ref::<&str>().map(|s| s.to_string()));
        Err(format!("panic: {}", text.unwrap_or_default()))
    })
}

/// Runs the rounds; fails with the shortest of the rounds that did.
/// `round` notes in its second argument what it did.
fn rounds(count: u64, round: impl Fn(u64, &mut String) -> Result<(), String>) {
    let mut failed = 0;
    let mut shortest: Option<String> = None;
    for n in 0..from_env("WEEP_HX_ROUNDS", count) {
        let mut said = String::new();
        if let Err(e) = no_panic(|| round(n, &mut said)) {
            failed += 1;
            let line = format!("round {n}: {said}=> {e}");
            if shortest.as_ref().is_none_or(|s| line.len() < s.len()) {
                shortest = Some(line);
            }
        }
    }
    assert!(failed == 0, "{failed} failed; {}", shortest.unwrap());
}

/// All undone is the text there was, all redone the text at the end.
#[test]
fn undo_goes_all_the_way_back_and_redo_returns() {
    let keys: Vec<&str> = KEYS.split_whitespace().collect();
    rounds(400, |n, said| {
        let mut rng = Rng::new(n);
        let text = rng.pick(TEXTS);
        *said = format!("{text:?} ");
        let mut run = start(text);
        let text = run.text();
        run.indenter = n % 2 == 0;
        run.clipboard = Some(rng.pick(&["c\r\nd\r\n", "é", "l\n", ""]).into());
        for _ in 0..rng.below(12) + 1 {
            let key = rng.pick(&keys);
            // These undo, or replay what may.
            if ["u", "U", ".", "q"].contains(&key) || len(&run) > LONG {
                continue;
            }
            *said += &format!("{key} ");
            run.keys(key);
            check(&run)?;
        }
        run.keys("<esc><esc><esc>");
        let end = run.text();
        run.keys(&"u".repeat(200));
        let back = run.text();
        check(&run)?;
        run.keys(&"U".repeat(400));
        let again = run.text();
        check(&run)?;
        match (back == text, again == end) {
            (false, _) => Err(format!("undone: {back:?}")),
            (_, false) => Err(format!("redone: {again:?}, was {end:?}")),
            _ => Ok(()),
        }
    });
}

/// What one command changed, one `u` takes back.
#[test]
fn one_command_is_one_undo() {
    let keys: Vec<&str> = KEYS.split_whitespace().collect();
    rounds(400, |n, said| {
        let mut rng = Rng::new(n);
        let text = rng.pick(TEXTS);
        *said = format!("{text:?} ");
        let mut run = start(text);
        run.clipboard = Some("c\r\nd".into());
        for _ in 0..12 {
            let key = rng.pick(&keys);
            if ["u", "U", ".", "q", "Q"].contains(&key) || len(&run) > LONG {
                continue;
            }
            *said += &format!("{key} ");
            let before = run.text();
            run.keys(key);
            // Out of insert mode and whatever waits for more.
            run.keys("<esc><esc><esc>");
            let after = run.text();
            if after == before {
                continue;
            }
            run.keys("u");
            let back = run.text();
            if back != before {
                return Err(format!("{before:?} to {after:?}, undone {back:?}"));
            }
            run.keys("U");
            let again = run.text();
            if again != after {
                return Err(format!("{after:?}, redone {again:?}"));
            }
        }
        Ok(())
    });
}

/// The text changed from outside between the keys: a reload, another
/// view's edits and undo.
#[test]
fn edits_from_outside_leave_the_selections_in_the_text() {
    let keys: Vec<&str> = KEYS.split_whitespace().collect();
    rounds(400, |n, said| {
        let mut rng = Rng::new(n);
        let mut run = start(rng.pick(TEXTS));
        run.changes = Some(vec![0..1, 2..2, 40..50]);
        for _ in 0..rng.below(25) + 1 {
            let len = len(&run);
            if len > LONG {
                break;
            }
            let buffer = &mut run.editor.buffer;
            match rng.below(6) {
                0 => {
                    let text = rng.pick(TEXTS);
                    *said += &format!("reload {text:?} ");
                    buffer.set_text(text);
                }
                1 => {
                    let from = rng.below(len + 1);
                    let to = (from + rng.below(9)).min(len);
                    let text = rng.pick(&["", "é\r\n", "\n\n", "\u{301}"]);
                    *said += &format!("edit {from}..{to} {text:?} ");
                    Cursor::new(buffer).replace_range(buffer, from..to, text);
                    // What the app draws before the next key.
                    run.view.carets(&run.editor.buffer, &run.editor.cursor);
                }
                2 => {
                    *said += "undo ";
                    Cursor::new(buffer).undo(buffer);
                }
                _ => {
                    let key = rng.pick(&keys);
                    *said += &format!("{key} ");
                    run.keys(key);
                    check(&run)?;
                }
            }
        }
        Ok(())
    });
}
