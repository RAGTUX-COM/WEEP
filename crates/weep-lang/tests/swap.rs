//! The table swapped while a run goes on (`docs/plugins.md`, "What is
//! live"): a process of its own, since the table is the process's.

use std::path::Path;
use weep_lang::{Rows, LANGUAGES};

#[test]
fn a_table_made_again_is_the_next_generation_and_the_old_rows_stay_whole() {
    let first = weep_lang::generation();
    let rust = weep_lang::of_path(Path::new("main.rs")).expect("the bundled table");
    assert_eq!(rust.id, "rust");
    let before = LANGUAGES.len();

    // The rust pack disabled while WEEP runs.
    let generation = weep_lang::replace(Rows::bundled(|id| id == "rust"));
    assert_eq!(generation, first + 1);
    assert_eq!(weep_lang::generation(), generation);
    assert_eq!(weep_lang::of_path(Path::new("main.rs")), None);
    assert_eq!(weep_lang::language("rust"), None);
    assert_eq!(weep_lang::server("rust-analyzer"), None);
    assert!(LANGUAGES.len() < before);
    assert!(weep_lang::present(["src/main.rs"]).is_empty());
    // A row handed out before is still a whole row, and a holder that
    // asks for its language by id still finds it, in an earlier table.
    assert_eq!(rust.name, "Rust");
    assert_eq!(rust.servers, ["rust-analyzer"]);
    let ever = weep_lang::language_ever("rust").expect("an earlier table had it");
    assert_eq!(ever, rust);
    assert_eq!(
        weep_lang::language_ever_by(|l| l.extensions.contains(&"rs")),
        Some(rust)
    );
    // What the current table has is found in it first.
    assert!(std::ptr::eq(
        weep_lang::language_ever("toml").unwrap(),
        weep_lang::language("toml").unwrap()
    ));

    // On again: the same rows by value, in a table of their own.
    let again = weep_lang::replace(Rows::bundled(|_| false));
    assert_eq!(again, generation + 1);
    let back = weep_lang::of_path(Path::new("main.rs")).unwrap();
    assert_eq!(back, rust, "equal by value");
    assert_eq!(LANGUAGES.len(), before);
    assert_eq!(
        weep_lang::present(["src/main.rs"])
            .iter()
            .map(|l| l.id)
            .collect::<Vec<_>>(),
        ["rust"]
    );
    // `install` is for the start alone.
    assert_eq!(
        weep_lang::install(Rows::default()),
        Err(weep_lang::AlreadyInUse)
    );
}
