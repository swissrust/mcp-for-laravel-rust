---
name: mcp
description: Gives AI agents tools, prompts, and resources that run inside a Laravel for Rust application, with the mcp-for-laravel-rust package. Use when registering or testing an MCP tool, prompt, or resource, when changing what agents may call, or when setting up Claude Code, Cursor, or VS Code to talk to the application.
---

# MCP for Laravel Rust

The `mcp` crate serves the Model Context Protocol from inside the application, so handlers can use its database, configuration, and services. Register everything in a service provider's `register`, next to what it belongs to.

| Register | With | For |
| --- | --- | --- |
| `Tool` | `mcp::register(tool)` | Something an agent calls |
| `Prompt` | `mcp::prompt(prompt)` | A ready-made instruction a person picks, such as a slash command |
| `Resource` | `mcp::resource(resource)` | Something an agent reads as context |

## Tools

```rust
use mcp::Tool;
use serde::Deserialize;
use serde_json::json;

#[derive(Deserialize)]
struct Day {
    day: String,
}

mcp::register(
    Tool::new("orders_count", "How many orders were placed on a day.")
        .text("day", "The day, as YYYY-MM-DD.")
        .handle_with(|asked: Day| async move {
            let orders = Order::query().where_date("created_at", &asked.day).count().await.map_err(|error| error.to_string())?;

            Ok(json!({ "day": asked.day, "orders": orders }))
        }),
);
```

- Name tools `thing_action`, in snake case. The description is what an agent decides by: say what the tool answers and when to use it.
- Arguments: `text`, `number`, `integer`, `choice(name, description, &[..])`, each with an `optional_` form, `flag`, or `argument(name, schema, required)` for any JSON Schema. Required arguments, types, and choices are checked before the handler runs.
- Prefer `handle_with(|asked: YourType| ..)` over `handle(|arguments| ..)`: the arguments arrive typed.
- Answer with `Ok` of a JSON object, a text, or a `mcp::Reply` (`Reply::text(..).and(Reply::image(&bytes, "image/png")).with_structured(json)`).
- Answer with `Err(message)` for what the agent can fix by calling differently. Write the message for the agent, in a sentence.
- Mark every tool that changes something: `.writes()`, `.destructive()` when it can't be taken back, `.only_adds()` when it only adds. Such tools are only offered with `MCP_ALLOW_WRITES=true`. Never leave a writing tool unmarked.
- Keep answers small. An answer over `MCP_LARGEST_ANSWER` (1 MiB) is replaced by a hint, so give tools that list things a `limit` and a filter.
- A handler has `MCP_TIMEOUT_SECONDS` (60). Queue what takes longer and answer with where to look.
- `.when(|| condition)` offers a tool, prompt, or resource only while the condition holds.

## Prompts

```rust
use mcp::{Message, Prompt};

mcp::prompt(
    Prompt::new("orders_review", "Reviews the orders of a day for anything unusual.")
        .argument("day", "The day, as YYYY-MM-DD.")
        .handle(|arguments| async move {
            let day = arguments["day"].as_str().unwrap_or_default();

            Ok(vec![Message::user(format!("Call orders_count for {day} and tell me what stands out."))])
        }),
);
```

Arguments are always texts: `argument` is required, `optional_argument` isn't.

## Resources

```rust
use mcp::Resource;

mcp::resource(
    Resource::new("order", "One order, with its lines.")
        .uri("shop://orders/{id}")
        .mime_type("application/json")
        .handle(|asked| async move {
            let id: u64 = asked["id"].as_str().and_then(|id| id.parse().ok()).ok_or("An order's ID is a number.")?;

            order_as_json(id).await.map_err(|error| error.to_string())
        }),
);
```

- Without `.uri`, the address is `app://resources/<name>`. With `{placeholders}` it is a template.
- The handler gets what stands in the placeholders, and the address as `uri`. An agent chooses those values: parse them, and never build a file path from one.
- Answer with text, or with `Vec<u8>` for binary content, and set `.mime_type` to match.

## Running

- `laravel mcp:install` writes the packages' skills to `.agents/skills` and adds the server to `.mcp.json` for Claude Code, and for Cursor and VS Code if their directory exists.
- `laravel mcp:serve` is the server over standard input and output. Nothing else may write to standard output while it runs: log to `stderr` (the default) or to files.
- `laravel mcp:tools` lists tools, prompts, and resources, and why one isn't offered.
- `laravel mcp:inspector` opens the MCP Inspector on the application.
- With `MCP_TOKEN` set (32 characters or more), `POST /api/mcp` serves the same over HTTP, to clients that send the token as a bearer token. `MCP_ALLOW` limits it to addresses.
- A client starts the server once per session. After registering something new, restart the server in the client.

## Testing

```rust
use serde_json::json;

#[laravel::test]
async fn orders_are_counted(_app: Application) {
    let answer = mcp::testing::tool("orders_count", json!({ "day": "2026-12-03" })).await;

    answer.assert_ok().assert_see("12");
    assert_eq!(answer.structured()["orders"], 12);
}
```

`mcp::testing::prompt(name, arguments)` and `mcp::testing::resource(uri)` work the same way. Assert with `assert_ok`, `assert_has_errors`, `assert_see`, and `assert_dont_see`. Take `app` in the test so that the providers have registered what you call.
