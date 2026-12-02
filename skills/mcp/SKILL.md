---
name: mcp
description: Gives AI agents tools that run inside a Laravel for Rust application, with the mcp-for-laravel-rust package. Use when registering an MCP tool, when changing what agents may call, or when setting up Claude Code to talk to the application.
---

# MCP tools

The `mcp` crate serves tools over the Model Context Protocol. Tools run inside the application, so they can use its database, configuration, and services.

## Registering a tool

Register tools in a service provider's `register`, next to what they belong to:

```rust
use mcp::Tool;
use serde_json::json;

mcp::register(
    Tool::new("orders_count", "How many orders were placed on a day.")
        .text("day", "The day, as YYYY-MM-DD.")
        .handle(|arguments| async move {
            let day = arguments["day"].as_str().unwrap_or_default();
            let orders = Order::query().where_date("created_at", day).count().await.map_err(|error| error.to_string())?;

            Ok(json!({ "day": day, "orders": orders }))
        }),
);
```

- Name tools `thing_action`, in snake case. The description is what an agent decides by: say what the tool answers and when to use it.
- Arguments: `text`, `optional_text`, `number`, `optional_number`, `flag`, or `argument(name, schema, required)` for any JSON Schema. Required arguments are checked before the handler runs.
- Answer with `Ok(json)`. Answer with `Err(message)` for what the agent can fix by calling differently; the message goes to the agent.
- Mark every tool that changes something with `.writes()`. Such tools are only offered with `MCP_ALLOW_WRITES=true`.

## Running

- `laravel mcp:install` writes the packages' skills to `.agents/skills` and adds the server to `.mcp.json` for Claude Code.
- `laravel mcp:serve` is the server over standard input and output. Nothing else may write to standard output while it runs: log to `stderr` (the default) or to files.
- `laravel mcp:tools` lists the tools and whether they are offered.
- With `MCP_TOKEN` set, `POST /api/mcp` serves the same tools over HTTP, to clients that send the token as a bearer token.

## Testing

Call tools through the HTTP endpoint in a feature test:

```rust
let answer: serde_json::Value = app
    .post("/api/mcp")
    .header("authorization", "Bearer secret")
    .json(json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": "orders_count", "arguments": { "day": "2026-12-02" } } }))
    .await
    .assert_ok()
    .json();

assert_eq!(answer["result"]["structuredContent"]["orders"], 12);
```
