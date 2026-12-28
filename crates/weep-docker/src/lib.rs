//! Docker for WEEP, without gpui (`docs/docker.md`): everything goes
//! through the `docker` command line, never the daemon's socket, so the
//! user's contexts, `DOCKER_HOST` and credentials are the CLI's business.
//!
//! - [`cli`]: one `docker` call with a time limit, and why it failed, told
//!   apart and in words (no CLI, no permission, no daemon).
//! - [`model`]: the CLI's JSON lines read tolerantly, a [`Snapshot`] of
//!   containers, images, volumes and networks; Compose projects by their
//!   containers' labels.
//! - [`tree`]: the Docker tool's rows.
//! - [`act`]: what is done to a row, as the CLI's arguments, and the words
//!   a deletion is asked with.
//! - [`watch`]: `docker events` while the tool is visible.
//! - [`stop`]: what ends a `docker run` whose container outlives its
//!   client. (Fleet's three run.json types as command lines are
//!   `weep_run::docker`.)
//! - [`files`]: a Dockerfile's first `FROM` and a Compose file's services.
//!
//! Nothing here deletes by a filter: there is no prune.

pub mod act;
pub mod cli;
pub mod files;
pub mod model;
pub mod stop;
pub mod tree;
pub mod watch;

pub use cli::{Docker, Error};
pub use model::Snapshot;
