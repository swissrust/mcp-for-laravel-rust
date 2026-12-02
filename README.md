# MCP for Laravel Rust

[![Tests](https://github.com/swissrust/mcp-for-laravel-rust/actions/workflows/tests.yml/badge.svg)](https://github.com/swissrust/mcp-for-laravel-rust/actions/workflows/tests.yml)
[![Crates.io](https://img.shields.io/crates/v/mcp-for-laravel-rust.svg)](https://crates.io/crates/mcp-for-laravel-rust)
[![License](https://img.shields.io/crates/l/mcp-for-laravel-rust.svg)](LICENSE.md)

A [Model Context Protocol](https://modelcontextprotocol.io) server for [Laravel for Rust](https://laravel.com/rust) applications. Register tools, and Claude Code and other AI agents can call them. The tools run inside your application, with its database, configuration, and services.

```
> How many orders did we get yesterday?

● app - orders_count (day: "2026-12-01")
  ⎿ { "day": "2026-12-01", "orders": 12 }
```

## Installation

```sh
cargo add mcp-for-laravel-rust
```

Register the service provider in `src/app.rs`:

```rust
Application::configure().with_providers(|providers| {
    providers.add(mcp::McpServiceProvider);
});
```

Then set the application up for agents:

```sh
laravel mcp:install
```

This adds the server to `.mcp.json`, where Claude Code finds it, and writes the [agent skills](https://agentskills.io) of your packages to `.agents/skills`. Open the application in Claude Code, allow the server, and ask.

## Tools

Register a tool in a service provider's `register`:

```rust
use mcp::Tool;
use serde_json::json;

mcp::register(
    Tool::new("orders_count", "How many orders were placed on a day.")
        .text("day", "The day, as YYYY-MM-DD.")
        .handle(|arguments| async move {
            let day = arguments["day"].as_str().unwrap_or_default().to_owned();
            let orders = orders_on(&day).await.map_err(|error| error.to_string())?;

            Ok(json!({ "day": day, "orders": orders }))
        }),
);
```

The description is what an agent decides by, so say what the tool answers and when to use it. A handler gets the arguments as JSON and answers with JSON. What it returns as `Err` goes to the agent as the tool's result, so the agent can read what went wrong and call again differently.

| Argument | |
| --- | --- |
| `text(name, description)` | Required text |
| `optional_text(name, description)` | Optional text |
| `number(name, description)` | Required number |
| `optional_number(name, description)` | Optional number |
| `flag(name, description)` | Optional yes or no |
| `argument(name, schema, required)` | Anything, described by a JSON Schema |

Required arguments are checked before the handler runs.

### Tools that change something

Mark a tool that changes something with `.writes()`:

```rust
Tool::new("orders_cancel", "Cancels an order.").number("id", "The order's ID.").writes()
```

Such tools aren't offered, and can't be called, unless `MCP_ALLOW_WRITES=true`. An agent that can only read can't break anything, so start there.

## Serving

### Standard input and output

`laravel mcp:serve` is what Claude Code starts. It reads one JSON-RPC message per line and writes one answer per line. Nothing else may write to standard output while it runs: keep your logs on `stderr`, which is the default, or in files.

`mcp:install` writes this to `.mcp.json`:

```json
{
  "mcpServers": {
    "app": { "command": "cargo", "args": ["run", "--quiet", "--", "mcp:serve"] }
  }
}
```

In production, point the command at your built binary instead.

### HTTP

With `MCP_TOKEN` set, `POST /api/mcp` serves the same tools to clients that present the token:

```sh
claude mcp add --transport http shop https://shop.example.com/api/mcp --header "Authorization: Bearer $MCP_TOKEN"
```

Without a token there is no endpoint, and none with a token shorter than 32 characters either. Create one with `openssl rand -hex 32`.

Whoever has the token can call every tool that is offered, so:

- Serve the endpoint over HTTPS only, and treat the token like a password.
- Limit it to the addresses that need it with `MCP_ALLOW`, such as your office or VPN. Behind a proxy, configure the framework's trusted proxies, or every request seems to come from the proxy.
- Leave `MCP_ALLOW_WRITES` off unless an agent has to change something.
- If only you, on your machine, talk to the application, don't set `MCP_TOKEN` at all: `mcp:serve` needs no network.

Anyone without the token, or from another address, gets a `404` and a line in the log (target `mcp`). Each request is answered with JSON; the server sends no events of its own, so it doesn't open a stream.

## Configuration

| Variable | Default | |
| --- | --- | --- |
| `MCP_TOKEN` | | The bearer token of the HTTP endpoint, at least 32 characters. Without one, there is no HTTP endpoint. |
| `MCP_ALLOW` | | The addresses and networks that may use the HTTP endpoint. Unset, the token alone decides. |
| `MCP_PATH` | `/mcp` | The endpoint's path under the API prefix. |
| `MCP_ALLOW_WRITES` | `false` | Whether tools marked with `.writes()` are offered. |

## Commands

| Command | |
| --- | --- |
| `mcp:install` | Writes the skills and adds the server to `.mcp.json` |
| `mcp:serve` | Serves the tools over standard input and output |
| `mcp:tools` | Lists the tools and whether they are offered |

## Skills for packages

A package can ship instructions for coding agents, and `mcp:install` writes them into the application:

```rust
mcp::skill("orders", include_str!("../skills/orders/SKILL.md"));
```

## What it doesn't do

- It serves tools. Resources, prompts, and sampling aren't supported.
- The HTTP endpoint has one token for everyone. For per-user access, put your own middleware in front of your own route and call `mcp::Server::answer`.

## License

MIT. See [LICENSE.md](LICENSE.md).
