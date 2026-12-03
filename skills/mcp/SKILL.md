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

## Who may call what

Over HTTP every caller has abilities, from its token. A tool that not everybody may call says what it needs:

```rust
Tool::new("orders_refund", "Refunds an order.")
    .writes()
    .requires("orders.refund")
    .limit(10, Duration::from_secs(60))
```

- Give every tool that writes, or that shows something not everybody may see, a `.requires`. A caller without the ability doesn't see the tool at all.
- `mcp::caller()` in a handler is who calls: `caller.name()` for logs, `caller.can("..")` for finer checks.
- Tokens and their abilities are in `MCP_TOKENS` (`name=token:ability ability`), or come from the function given to `mcp::authenticate_with`. Never write a token into a committed file.
- `.limit(times, per)` for tools that are expensive or send something.
- A part of the tools for a team is an endpoint: `mcp::endpoint(Endpoint::new("support").only(["orders_*"]).requires("support"))`, at `/api/mcp/support`.

## Tools that take long, ask, or promise

- **Progress:** call `mcp::progress(done, Some(total), "What is happening")` in a loop. Nothing else is needed.
- **Stopping:** a handler is stopped at its next `.await` when the client gives up. Check `mcp::is_cancelled()` only inside long work without an `.await`. Write several changes in one transaction.
- **Asking the user** before something that can't be undone:

  ```rust
  match mcp::answer("confirm") {
      None => Ok(Reply::ask("confirm", Form::new("Delete them?").flag("sure", "Yes"))),
      Some(Answer::Accepted(form)) if form["sure"] == true => { /* do it */ }
      Some(_) => Ok(Reply::text("Nothing was deleted.")),
  }
  ```

  The handler runs from its start again when the answer comes: change nothing before the question is answered. Never ask for passwords or tokens in a form.
- **`.output(schema)`** is checked: an answer that doesn't fit fails the call. Keep the schema and the answer in one place, and test the tool.
- **`.complete("argument", |typed, known| ..)`** on a prompt suggests values while a person types.
- After something changed that decides what is offered (`.when`), call `mcp::tools_changed()`; after a resource's content changed, `mcp::resource_updated(uri)`.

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

To test as a caller, or a tool that asks:

```rust
let support = mcp::testing::client().acting_as(Caller::new("support").allow(["orders.read"]));
support.tool("orders_refund", json!({ "order": 7 })).await.assert_has_errors();

let sure = mcp::testing::client().answering("confirm", json!({ "sure": true }));
sure.tool("orders_delete", json!({ "day": "2026-12-03" })).await.assert_ok();
```

Test every `.requires` from both sides: a caller who has the ability, and one who doesn't.
