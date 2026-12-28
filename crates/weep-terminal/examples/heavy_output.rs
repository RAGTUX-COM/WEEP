//! M13's measurement of heavy output (`docs/roadmap.md`, M13, "Done when"):
//! what the status scanner costs on bytes that are no report.
//!
//!     cargo run --release -p weep-terminal --example heavy_output [megabytes]
//!
//! Three kinds of output (plain lines, coloured words, OSC 8 links with
//! titles), each read three ways: by the scanner alone, by Alacritty's
//! parser alone into a grid, and end to end, `cat` of a file of it in a
//! [`Terminal`] until the shell has ended (the PTY, the scanner in the read
//! and the parser). The last, run on a build without the scanner (the same
//! file from `fn end_to_end` down, on the commit before M13), gives the
//! difference.

use alacritty_terminal::event::VoidListener;
use alacritty_terminal::term::test::TermSize;
use alacritty_terminal::term::{Config, Term};
use alacritty_terminal::vte::ansi::Processor;
use std::io::Write;
use std::sync::Arc;
use std::time::{Duration, Instant};
use weep_terminal::status::Scanner;
use weep_terminal::{CursorShape, Profile, Size, Terminal};

/// `megabytes` of each kind of output.
fn kinds(megabytes: usize) -> Vec<(&'static str, Vec<u8>)> {
    let want = megabytes * 1024 * 1024;
    let fill = |line: &dyn Fn(usize) -> String| {
        let mut bytes = Vec::with_capacity(want + 256);
        let mut n = 0;
        while bytes.len() < want {
            bytes.extend_from_slice(line(n).as_bytes());
            n += 1;
        }
        bytes
    };
    vec![
        (
            "plain lines",
            fill(&|n| format!("{n:08} the quick brown fox jumps over the lazy dog, again\r\n")),
        ),
        (
            "coloured words",
            fill(&|n| {
                format!(
                    "\x1b[1;32m{n:08}\x1b[0m \x1b[38;5;{}mwarning\x1b[0m: \x1b[4munused\x1b[0m \x1b[36mvariable\x1b[0m\r\n",
                    n % 256
                )
            }),
        ),
        (
            "links and titles",
            fill(&|n| {
                format!(
                    "\x1b]0;job {n}\x07\x1b]8;;file:///tmp/a/{n}.rs\x1b\\src/{n}.rs\x1b]8;;\x1b\\:12:5\r\n"
                )
            }),
        ),
    ]
}

fn rate(bytes: usize, took: Duration) -> String {
    let per_second = bytes as f64 / took.as_secs_f64();
    if per_second >= 1e9 {
        format!("{:.2} GB/s", per_second / 1e9)
    } else {
        format!("{:.0} MB/s", per_second / 1e6)
    }
}

/// The best of three, in the reads' size the event loop makes (its buffer
/// is 1 MiB; a PTY hands over far less at a time).
fn best(bytes: &[u8], mut read: impl FnMut(&[u8])) -> Duration {
    (0..3)
        .map(|_| {
            let start = Instant::now();
            for chunk in bytes.chunks(65536) {
                read(chunk);
            }
            start.elapsed()
        })
        .min()
        .unwrap_or_default()
}

fn scanner_alone(bytes: &[u8]) -> Duration {
    let mut scanner = Scanner::default();
    let mut heard = 0usize;
    let took = best(bytes, |chunk| scanner.read(chunk, |_| heard += 1));
    assert_eq!(heard, 0, "this output reports nothing");
    took
}

fn parser_alone(bytes: &[u8]) -> Duration {
    let size = TermSize::new(120, 40);
    let mut term = Term::new(Config::default(), &size, VoidListener);
    let mut parser: Processor = Processor::new();
    best(bytes, |chunk| parser.advance(&mut term, chunk))
}

/// `cat` of the bytes in a terminal, until its shell has ended.
fn end_to_end(bytes: &[u8]) -> Duration {
    let mut file = tempfile_in_tmp();
    file.1.write_all(bytes).expect("write");
    file.1.flush().expect("flush");
    let size = Size {
        cols: 120,
        rows: 40,
        cell_width: 8,
        cell_height: 16,
    };
    let script = format!("cat '{}'", file.0.display());
    let took = (0..3)
        .map(|_| {
            let start = Instant::now();
            let mut terminal = Terminal::spawn(
                &Profile::new("probe", "/bin/sh", vec!["-c".into(), script.clone()]),
                None,
                size,
                10_000,
                CursorShape::Block,
                Arc::new(|| {}),
            )
            .expect("spawn");
            while terminal.exited.is_none() {
                terminal.pump();
                std::thread::sleep(Duration::from_millis(1));
            }
            start.elapsed()
        })
        .min()
        .unwrap_or_default();
    let _ = std::fs::remove_file(&file.0);
    took
}

fn tempfile_in_tmp() -> (std::path::PathBuf, std::fs::File) {
    let path = std::env::temp_dir().join(format!("weep-heavy-output-{}", std::process::id()));
    let file = std::fs::File::create(&path).expect("a file in the temporary folder");
    (path, file)
}

fn main() {
    let megabytes = std::env::args()
        .nth(1)
        .and_then(|a| a.parse().ok())
        .unwrap_or(200);
    println!("{megabytes} MB of each kind, the best of three");
    for (name, bytes) in kinds(megabytes) {
        let scanner = scanner_alone(&bytes);
        let parser = parser_alone(&bytes);
        let whole = end_to_end(&bytes);
        println!(
            "{name}: scanner alone {}, parser alone {}, in a terminal {} ({:.2} s)",
            rate(bytes.len(), scanner),
            rate(bytes.len(), parser),
            rate(bytes.len(), whole),
            whole.as_secs_f64()
        );
    }
}
