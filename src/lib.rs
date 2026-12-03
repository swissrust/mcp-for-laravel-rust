//! A Model Context Protocol server for Laravel for Rust applications.
//!
//! Register tools, and Claude Code and other AI agents can call them. The tools run inside your
//! application, with its configuration, database, and services. [`Prompt`]s give people
//! ready-made instructions, and [`Resource`]s give agents something to read.
//!
//! ```
//! use mcp::Tool;
//! use serde_json::json;
//!
//! mcp::register(
//!     Tool::new("orders_count", "How many orders were placed on a day.")
//!         .text("day", "The day, as YYYY-MM-DD.")
//!         .handle(|arguments| async move { Ok(json!({ "day": arguments["day"], "orders": 12 })) }),
//! );
//! ```
//!
//! `laravel mcp:serve` serves them over standard input and output, which is how Claude Code
//! starts a server on your machine. With `MCP_TOKEN` set, `POST /api/mcp` serves them over HTTP.

mod commands;
mod config;
mod http;
mod prompt;
mod provider;
mod registry;
mod reply;
mod resource;
mod server;
pub mod testing;
mod tool;

pub use config::McpConfig;
pub use prompt::{Message, Prompt, prompt, prompts};
pub use provider::McpServiceProvider;
pub use reply::Reply;
pub use resource::{Body, Resource, resource, resources};
pub use server::Server;
pub use tool::{Tool, register, skill, skills, tools};
