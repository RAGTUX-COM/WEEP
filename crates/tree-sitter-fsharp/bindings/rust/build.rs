//! Unzips the two published `parser.c` files, writes their parse tables
//! compact (`compact.rs`) and compiles them with their external scanners.

use std::io::Read;
use std::path::{Path, PathBuf};

mod compact;

fn main() {
    let out = PathBuf::from(std::env::var("OUT_DIR").unwrap());
    println!("cargo:rerun-if-changed=bindings/rust/compact.rs");
    println!("cargo:rerun-if-changed=common/scanner.h");
    let mut c_config = cc::Build::new();
    // The two grammars' copies of tree-sitter's headers are the same file:
    // one is kept, for both parsers and the scanners' shared `common/scanner.h`.
    c_config.std("c11").include("fsharp/src").warnings(false);
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        c_config.flag("-utf-8");
    }
    for grammar in ["fsharp", "fsharp_signature"] {
        let src_dir = Path::new(grammar).join("src");
        let zipped = src_dir.join("parser.c.gz");
        println!("cargo:rerun-if-changed={}", zipped.display());
        let mut published = String::new();
        flate2::read::GzDecoder::new(std::fs::File::open(&zipped).expect("parser.c.gz"))
            .read_to_string(&mut published)
            .expect("parser.c.gz unzips to text");
        let parser =
            compact::compact(&published).unwrap_or_else(|e| panic!("{grammar}/parser.c: {e}"));
        let dir = out.join(grammar);
        std::fs::create_dir_all(&dir).expect("OUT_DIR is writable");
        let parser_path = dir.join("parser.c");
        std::fs::write(&parser_path, parser).expect("OUT_DIR is writable");
        c_config.file(&parser_path);
        let scanner_path = src_dir.join("scanner.c");
        c_config.file(&scanner_path);
        println!("cargo:rerun-if-changed={}", scanner_path.display());
    }
    c_config.compile("tree-sitter-fsharp");
}
