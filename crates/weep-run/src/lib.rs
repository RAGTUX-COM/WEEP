//! WEEP's run configurations, free of gpui: Fleet's `run.json` (a
//! workspace's `.weep/run.json`, read over `.fleet/run.json`) as data
//! ([`RunConfig`], [`RunFile`]), the command a configuration resolves to
//! ([`Command`]: `command` rows run their program, `cargo` rows run `cargo`
//! with their `cargoArgs`, `npm` and `node` rows their package manager and
//! Node.js, [`node`], `python` and `python-tests` rows the
//! workspace's Python, [`python`], Fleet's `dotnet` and
//! `dotnet-launch-settings` rows and WEEP's own .NET rows the SDK's
//! `dotnet`, [`dotnet`], Fleet's `go` rows `go run`, [`go`], Fleet's `gradle`, `maven`,
//! `maven-run` and `java-source-run` rows Gradle, Maven and `java`, [`jvm`],
//! WEEP's `weep.web-check` rows a web project's own checker, [`web_check`],
//! `weep.jig` rows `jig`, [`jig`]), and a running process whose output
//! arrives line by line ([`Run`]); debugging a `cargo` row builds it with
//! cargo's JSON messages and picks the executable from its artifacts
//! ([`cargo`], M8); `dependsOn`'s order ([`chain`]). Fleet's field names
//! are the vocabulary (`documentation.yaml` of the run plugin: `name`,
//! `workingDir`, `environment`, `environmentFile`, `dependsOn`,
//! `allowParallelRun`, `program`, `args`).

pub mod ask;
pub mod cargo;
pub mod chain;
pub mod cmake;
pub mod config;
pub mod docker;
pub mod dotnet;
pub mod go;
pub mod go_test;
pub mod http;
pub mod jig;
pub mod jvm;
pub mod node;
pub mod process;
pub mod python;
pub mod testing;
pub mod watched;
pub mod web_check;

pub use chain::{halt_note, next_step, run_order, unrunnable, OrderError, StepEnd};
pub use config::{Command, RunConfig, RunFile};
pub use process::{restore_sigchld, Event, LeftRuns, Run};
pub use watched::{watched, Watched, WatchedEvent, Worker};
