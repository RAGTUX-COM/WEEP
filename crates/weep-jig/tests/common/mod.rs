//! A jigfile with an import and two modules, whose every command would
//! leave a file named `*-RAN` were it run.

use std::path::Path;

pub const JIGFILE: &str = r#"#!/usr/bin/env -S jig --file
# Tasks

version := `touch BACKTICK-RAN; echo 1`
import "tools/common.jig"

# Database tasks
[group("data")]
mod db "sub/db.jig"
mod lib "sub/lib"
[private]
mod hidden "sub/lib"

alias h := hello
alias c := common

# Say it
#
# More of it.
[group("say")]
hello(
    # Who
    name,
    --shout,
    --to -t: string,
    --quiet: bool = false,
    more: [path] = [],
):
    echo {{name}} {{version}}; touch RECIPE-RAN

[doc("Where: \"here\""), default]
here:
    pwd

[no-cd]
there: here
    pwd

[confirm("Sure {{version}}?")]
wipe:
    echo wiped

[private]
hid:
    echo hid

needs: here lib::ask

pick(which: choices(`touch CHOICES-RAN; echo a`), how: "a" | "b" = "a", --on: bool):
    echo {{which}}
"#;

pub fn write(root: &Path) {
    let put = |rel: &str, text: &str| {
        let path = root.join(rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    };
    put("jigfile", JIGFILE);
    put("tools/common.jig", "# From tools\ncommon:\n    pwd\n");
    put(
        "sub/db.jig",
        "# Apply them\nmigrate(target = `touch DEFAULT-RAN; echo x`):\n    pwd\n\nmod deep\n",
    );
    put("sub/deep/mod.jig", "[group('g')]\ndown:\n    pwd\n");
    put("sub/lib/jigfile", "[confirm('Really?')]\nask:\n    pwd\n");
}

/// Whether anything of the jigfile ran.
pub fn ran(root: &Path) -> bool {
    let mut folders = vec![root.to_path_buf()];
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(folder).unwrap().flatten() {
            if entry.path().is_dir() {
                folders.push(entry.path());
            } else if entry.file_name().to_string_lossy().ends_with("-RAN") {
                return true;
            }
        }
    }
    false
}
