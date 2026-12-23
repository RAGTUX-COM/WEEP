//! Lists the words WEEP's spellchecker finds misspelt in a Markdown file,
//! with the bundled dictionary alone: `cargo run -p weep-spell --example
//! misspelt -- README.md`.
use std::sync::Arc;
use weep_spell::{dict::Dictionary, text, words::WordList, Region, Speller};

fn main() {
    let path = std::env::args().nth(1).expect("a file");
    let src = std::fs::read_to_string(&path).expect("read");
    let speller = Speller::new(vec![Arc::new(Dictionary::bundled())], WordList::default());
    let regions: Vec<_> = text::markdown_ranges(&src)
        .into_iter()
        .map(|r| (r, Region::Prose))
        .collect();
    for r in speller.misspellings(&src, &regions, None) {
        let line = src[..r.start].matches('\n').count() + 1;
        println!("{line}\t{}", &src[r]);
    }
}
