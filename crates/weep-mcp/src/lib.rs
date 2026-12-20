//! WEEP's database tools for agents, over MCP (the databases pack's step 14,
//! `docs/databases.md`), free of gpui.
//!
//! - [`server`]: MCP's Streamable HTTP on 127.0.0.1, a port and a bearer
//!   token per WEEP process, a path per workspace; off until the user's
//!   `weep.database.mcp.enabled` starts it.
//! - [`http`]: the little HTTP/1.1 it needs, on `std::net`; [`rpc`]: the
//!   JSON-RPC messages of the handshake and the tools.
//! - [`tools`]: the tools, WEEP's own names and words, done through a
//!   [`host::Host`] (the app's store of a workspace).
//! - [`permission`]: read schema, write schema, read data, write data, each
//!   allowed, asked or denied; a SQL statement's kind by `weep_db::script`'s
//!   lexer.
//! - [`config`]: the project `.mcp.json` that names the server through the
//!   environment WEEP gives its terminals.
//!
//! A password never passes through any of it.

pub mod config;
pub mod host;
pub mod http;
pub mod permission;
pub mod rpc;
pub mod server;
pub mod tools;

pub use host::{Answer, Ask, ConnectionSummary, Host, Tested};
pub use permission::{Category, Mode, Permissions};
pub use server::Server;

/// The settings key that starts the server, off by default.
pub const ENABLED: &str = "weep.database.mcp.enabled";
