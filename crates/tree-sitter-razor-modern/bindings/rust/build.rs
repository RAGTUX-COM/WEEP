//! Unzips the published `parser.c`, writes its parse tables compact
//! (`compact.rs`) and compiles it with the external scanner.

use std::io::Read;
use std::path::{Path, PathBuf};

mod compact;

fn main() {
    let src_dir = Path::new("src");
    let zipped = src_dir.join("parser.c.gz");
    println!("cargo:rerun-if-changed={}", zipped.display());
    println!("cargo:rerun-if-changed=bindings/rust/compact.rs");
    let mut published = String::new();
    flate2::read::GzDecoder::new(std::fs::File::open(&zipped).expect("src/parser.c.gz"))
        .read_to_string(&mut published)
        .expect("src/parser.c.gz unzips to text");
    let parser = compact::compact(&published).unwrap_or_else(|e| panic!("parser.c: {e}"));
    let out = PathBuf::from(std::env::var("OUT_DIR").unwrap());
    let parser_path = out.join("parser.c");
    std::fs::write(&parser_path, parser).expect("OUT_DIR is writable");

    let mut c_config = cc::Build::new();
    c_config.std("c11").include(src_dir).warnings(false);
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        c_config.flag("-utf-8");
    }
    c_config.file(&parser_path);
    let scanner_path = src_dir.join("scanner.c");
    c_config.file(&scanner_path);
    println!("cargo:rerun-if-changed={}", scanner_path.display());
    c_config.compile("tree-sitter-razor-modern");
}
