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
