//! The Python pack's rung 5 (`docs/python.md`): `pyproject.toml` and
//! `requirements.txt` for the common tools, free of gpui, as `weep-npm` is
//! for `package.json`.
//!
//! Two lanes fill it: `lane/py-build` (the project behind the build tool's
//! seam and Coverage) and `lane/py-help` (the manifests read with char
//! ranges and version help over PyPI behind `weep_crates::Helper`).

// lane/py-help: the manifests' help over PyPI.
pub mod help;
pub mod installed;
pub mod manifest;
pub mod registry;
pub mod spec;

pub use help::PyHelp;

/// The manifest help of the build tool with this name, of this crate's
/// (`pyproject`, the name Python's row gives its build tool), beside
/// `weep_crates::help` and `weep_npm::manifest_help`.
pub fn manifest_help(build_tool: &str) -> Option<std::sync::Arc<weep_crates::Help>> {
    static HELPS: std::sync::LazyLock<[std::sync::Arc<weep_crates::Help>; 1]> =
        std::sync::LazyLock::new(|| [std::sync::Arc::new(help::HELP)]);
    HELPS.iter().find(|h| h.build_tool == build_tool).cloned()
}

#[cfg(test)]
mod help_tests {
    #[test]
    fn the_tables_name_finds_the_help() {
        let help = super::manifest_help("pyproject").unwrap();
        assert_eq!(help.lookups_key, "weep.pypi.registryLookups");
        assert!(super::manifest_help("npm").is_none());
        // Beside cargo's, not in its place.
        assert!(weep_crates::help("pyproject").is_none());
    }
}
