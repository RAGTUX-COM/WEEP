//! Reads an index file and prints its packs, or why it is refused:
//! `cargo run -p weep-pack-index --example read_index -- <index.json>`
//! (weep-site's `dist/weep/packs/index.json` after its build).
fn main() {
    let Some(path) = std::env::args().nth(1) else {
        eprintln!("usage: read_index <index.json>");
        std::process::exit(2);
    };
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| {
        eprintln!("{path}: {e}");
        std::process::exit(2)
    });
    match weep_pack_index::parse(&text) {
        Ok(index) => {
            for e in &index.packs {
                println!(
                    "{} {} {} bytes {}",
                    e.id, e.version, e.archive.size, e.archive.sha256
                );
            }
        }
        Err(why) => {
            eprintln!("{why}");
            std::process::exit(1);
        }
    }
}
