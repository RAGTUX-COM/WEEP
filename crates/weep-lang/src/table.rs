//! The bundled table's order: the bundled packs, the Rust pack first
//! (the pack every common tool is tried on first), each where its rows
//! stood before they moved into `packs/` (`docs/plugins.md`, step 1), the
//! web rows in the order their three packs hold them ("The web rows").
//! No row is written in Rust any more.

use super::{Bundled, Part};

/// The bundled packs, their files compiled in, in the table's order.
pub static PACKS: &[Bundled] = &[
    Bundled {
        id: "rust",
        manifest: include_str!("../../../packs/rust/pack.toml"),
        languages: include_str!("../../../packs/rust/languages.toml"),
    },
    Bundled {
        id: "c-cpp",
        manifest: include_str!("../../../packs/c-cpp/pack.toml"),
        languages: include_str!("../../../packs/c-cpp/languages.toml"),
    },
    Bundled {
        id: "toml",
        manifest: include_str!("../../../packs/toml/pack.toml"),
        languages: include_str!("../../../packs/toml/languages.toml"),
    },
    Bundled {
        id: "jig",
        manifest: include_str!("../../../packs/jig/pack.toml"),
        languages: include_str!("../../../packs/jig/languages.toml"),
    },
    Bundled {
        id: "web",
        manifest: include_str!("../../../packs/web/pack.toml"),
        languages: include_str!("../../../packs/web/languages.toml"),
    },
    Bundled {
        id: "json",
        manifest: include_str!("../../../packs/json/pack.toml"),
        languages: include_str!("../../../packs/json/languages.toml"),
    },
    Bundled {
        id: "markdown",
        manifest: include_str!("../../../packs/markdown/pack.toml"),
        languages: include_str!("../../../packs/markdown/languages.toml"),
    },
    Bundled {
        id: "sql",
        manifest: include_str!("../../../packs/sql/pack.toml"),
        languages: include_str!("../../../packs/sql/languages.toml"),
    },
    Bundled {
        id: "web-frameworks",
        manifest: include_str!("../../../packs/web-frameworks/pack.toml"),
        languages: include_str!("../../../packs/web-frameworks/languages.toml"),
    },
    Bundled {
        id: "python",
        manifest: include_str!("../../../packs/python/pack.toml"),
        languages: include_str!("../../../packs/python/languages.toml"),
    },
    Bundled {
        id: "dotnet",
        manifest: include_str!("../../../packs/dotnet/pack.toml"),
        languages: include_str!("../../../packs/dotnet/languages.toml"),
    },
    Bundled {
        id: "go",
        manifest: include_str!("../../../packs/go/pack.toml"),
        languages: include_str!("../../../packs/go/languages.toml"),
    },
    Bundled {
        id: "jvm",
        manifest: include_str!("../../../packs/jvm/pack.toml"),
        languages: include_str!("../../../packs/jvm/languages.toml"),
    },
    Bundled {
        id: "http",
        manifest: include_str!("../../../packs/http/pack.toml"),
        languages: include_str!("../../../packs/http/languages.toml"),
    },
    Bundled {
        id: "yaml",
        manifest: include_str!("../../../packs/yaml/pack.toml"),
        languages: include_str!("../../../packs/yaml/languages.toml"),
    },
    Bundled {
        id: "docker",
        manifest: include_str!("../../../packs/docker/pack.toml"),
        languages: include_str!("../../../packs/docker/languages.toml"),
    },
    Bundled {
        id: "shell",
        manifest: include_str!("../../../packs/shell/pack.toml"),
        languages: include_str!("../../../packs/shell/languages.toml"),
    },
];

/// The bundled table, in its order: the table WEEP had before its rows
/// moved into packs, row for row, but for the web rows' order, which is
/// their packs' (`docs/plugins.md`, "The web rows").
pub static PARTS: &[Part] = &[
    Part::Pack(&PACKS[0]),
    Part::Pack(&PACKS[1]),
    Part::Pack(&PACKS[2]),
    Part::Pack(&PACKS[3]),
    Part::Pack(&PACKS[4]),
    Part::Pack(&PACKS[5]),
    Part::Pack(&PACKS[6]),
    Part::Pack(&PACKS[7]),
    Part::Pack(&PACKS[8]),
    Part::Pack(&PACKS[9]),
    Part::Pack(&PACKS[10]),
    Part::Pack(&PACKS[11]),
    Part::Pack(&PACKS[12]),
    Part::Pack(&PACKS[13]),
    Part::Pack(&PACKS[14]),
    Part::Pack(&PACKS[15]),
    Part::Pack(&PACKS[16]),
];

#[cfg(test)]
mod tests {
    /// Two packs added side by side both write the last line of `PARTS`,
    /// which a merge keeps once: the second would leave the table unseen.
    #[test]
    fn every_bundled_pack_is_a_part() {
        assert_eq!(super::PARTS.len(), super::PACKS.len());
    }
}
