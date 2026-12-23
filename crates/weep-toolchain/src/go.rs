//! The Go pack (`docs/go.md`): the environment of every Go process WEEP
//! starts. Rung 2 added Go's toolchain kind ([`toolchain`]: a GOROOT, `go
//! version`, the `go` and `toolchain` lines of `go.mod` and `go.work`, Go's
//! settings read from its files).
//!
//! The `go` command reaches the network by itself in two ways, and WEEP
//! keeps both from happening unasked (rule 4 of admission; `docs/go.md`,
//! "The network"):
//!
//! - **A toolchain.** Under `GOTOOLCHAIN=auto` (the default), a module
//!   whose `go.mod` names a newer `go` or `toolchain` than the one installed
//!   makes any `go` command (`go list`, which gopls runs; `go version` in
//!   the module's folder) download that toolchain from the module proxy.
//!   [`environment`] sets `GOTOOLCHAIN=local`: the installed Go runs, and a
//!   module that needs a newer one says so ("go.mod requires go >= …").
//! - **Modules.** `go list` downloads a required module that is not in the
//!   module cache. [`environment`] sets `GOPROXY=off`: what is not in the
//!   cache is said missing ("module lookup disabled by GOPROXY=off"). The
//!   user's own settings may give gopls another proxy through its own `env`
//!   setting (`weep.gopls.env`, read from the user's settings alone).
//!
//! An install on the user's click ([`install_environment`]) is the one
//! process that is let reach the module proxy: `go install` of the one
//! package clicked, into WEEP's folder.

use std::path::Path;

pub mod toolchain;
pub use toolchain::KIND;

/// The variables every Go process WEEP starts gets (gopls; rung 2's
/// probes, which must also not download a toolchain): no toolchain switch,
/// no module download. Each one set, nothing taken away.
pub fn environment() -> Vec<(String, Option<String>)> {
    vec![
        ("GOTOOLCHAIN".into(), Some("local".into())),
        ("GOPROXY".into(), Some("off".into())),
    ]
}

/// The variables of every Go process the user starts by a click (a run, a
/// test run, a debug session, a build tool's row): the user's own Go
/// environment (`GOPROXY`, `GOFLAGS`) kept, but no toolchain switched to
/// and downloaded (decision 12, `docs/go.md`). The row's own variables go
/// over these.
pub fn user_environment() -> Vec<(String, String)> {
    vec![("GOTOOLCHAIN".into(), "local".into())]
}

/// The variables of `go install <package>@<version>` into `folder` on the
/// user's click: its program put in `folder` (`GOBIN`), no toolchain
/// downloaded besides it (`GOTOOLCHAIN=local`: a Go too old for the
/// package fails and says which it needs), and nothing of the user's
/// `GOFLAGS` or a `go.work` above the folder taken into the install.
pub fn install_environment(folder: &Path) -> Vec<(String, Option<String>)> {
    vec![
        ("GOBIN".into(), Some(folder.display().to_string())),
        ("GOTOOLCHAIN".into(), Some("local".into())),
        ("GOFLAGS".into(), None),
        ("GOWORK".into(), Some("off".into())),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_go_process_downloads_nothing_and_an_install_only_its_package() {
        let env = environment();
        assert!(env.contains(&("GOTOOLCHAIN".into(), Some("local".into()))));
        assert!(env.contains(&("GOPROXY".into(), Some("off".into()))));
        assert_eq!(crate::environment_of("go"), env);
        let install = install_environment(Path::new("/w/servers/gopls"));
        assert!(install.contains(&("GOBIN".into(), Some("/w/servers/gopls".into()))));
        assert!(install.contains(&("GOFLAGS".into(), None)));
        assert!(!install.iter().any(|(name, _)| name == "GOPROXY"));
    }
}
