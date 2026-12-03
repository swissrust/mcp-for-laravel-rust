# MCP for Laravel Rust

[![Tests](https://github.com/swissrust/mcp-for-laravel-rust/actions/workflows/tests.yml/badge.svg)](https://github.com/swissrust/mcp-for-laravel-rust/actions/workflows/tests.yml)
[![Crates.io](https://img.shields.io/crates/v/mcp-for-laravel-rust.svg)](https://crates.io/crates/mcp-for-laravel-rust)
[![License](https://img.shields.io/crates/l/mcp-for-laravel-rust.svg)](LICENSE.md)

A [Model Context Protocol](https://modelcontextprotocol.io) server for [Laravel for Rust](https://laravel.com/rust) applications. Register tools, and Claude Code and other AI agents can call them. The tools run inside your application, with its database, configuration, and services. Prompts give people ready-made instructions, and resources give agents something to read.

```
> How many orders did we get yesterday?

● app - orders_count (day: "2026-12-01")
  ⎿ { "day": "2026-12-01", "orders": 12 }
```

- [Installation](#installation)
- [Tools](#tools): [arguments](#arguments), [typed arguments](#typed-arguments), [answers](#answers), [tools that change something](#tools-that-change-something), [hints for clients](#hints-for-clients), [conditions](#offering-something-only-sometimes)
- [Prompts](#prompts)
- [Resources](#resources)
- [Serving](#serving): [standard input and output](#standard-input-and-output), [HTTP](#http)
- [Limits that protect the server](#limits-that-protect-the-server)
- [Configuration](#configuration)
- [Commands](#commands)
- [Testing](#testing)
- [Skills for packages](#skills-for-packages)
- [Coming from Laravel MCP for PHP](#coming-from-laravel-mcp-for-php)
- [Troubleshooting](#troubleshooting)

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

This adds the server to `.mcp.json`, where Claude Code finds it, and writes the [agent skills](https://agentskills.io) of your packages to `.agents/skills`. If the application has a `.cursor` or `.vscode` directory, the server is added for Cursor and VS Code too. Open the application in your client, allow the server, and ask.

## Tools

A tool is something an agent can call. Register it in a service provider's `register`:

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

The description is what an agent decides by, so say what the tool answers and when to use it. A name holds letters, digits, `_`, `-`, and `.`; a tool with another name isn't registered, and the log says so. `.title("Count orders")` gives it a name for people.

### Arguments

| Argument | |
| --- | --- |
| `text(name, description)` | Required text |
| `optional_text(name, description)` | Optional text |
| `number(name, description)` | Required number |
| `optional_number(name, description)` | Optional number |
| `integer(name, description)` | Required whole number, such as an ID |
| `optional_integer(name, description)` | Optional whole number, such as a limit |
| `choice(name, description, &["a", "b"])` | Required, one of a few texts |
| `optional_choice(name, description, &["a", "b"])` | Optional, one of a few texts |
| `flag(name, description)` | Optional yes or no |
| `argument(name, schema, required)` | Anything, described by a JSON Schema |

Before the handler runs, the server checks that every required argument is there, that each argument has the type its schema names, and that a choice is one of the choices. What doesn't fit is told to the agent in a sentence, such as ``The argument `id` must be a whole number.``, and the agent calls again. A schema you pass to `argument` can say more than a type; the rest is your handler's to check.

### Typed arguments

Instead of picking values out of JSON, read the arguments into a type of yours with `handle_with`:

```rust
use serde::Deserialize;

#[derive(Deserialize)]
struct Refund {
    order: u64,
    reason: Option<String>,
}

mcp::register(
    Tool::new("orders_refund", "Refunds an order.")
        .integer("order", "The order's ID.")
        .optional_text("reason", "Why, for the customer's receipt.")
        .destructive()
        .handle_with(|refund: Refund| async move {
            refund_order(refund.order, refund.reason).await.map_err(|error| error.to_string())?;

            Ok(format!("Order {} is refunded.", refund.order))
        }),
);
```

Arguments that don't fit the type are told to the agent, and the handler doesn't run.

### Answers

A handler answers with `Ok` of any of these:

| Answer | What the agent gets |
| --- | --- |
| A JSON object, `json!({ .. })` | Structured data, and the same as text for clients that only read text |
| A `String` or `&str` | Text |
| A `Reply` | What you build: several pieces, images, audio, metadata |

What it returns as `Err(message)` goes to the agent as the tool's result, marked as an error, so the agent can read what went wrong and call again differently. Write it for the agent: `There is no order 8.` helps, a stack trace doesn't.

```rust
use mcp::Reply;

Ok(Reply::text("Orders, week 49")
    .and(Reply::image(&chart_png, "image/png"))
    .with_structured(json!({ "week": 49, "orders": 310 })))
```

| `Reply` | |
| --- | --- |
| `Reply::text(text)` | Text |
| `Reply::error(message)` | An error, the same as `Err(message)` |
| `Reply::image(bytes, mime_type)` | An image, such as a chart |
| `Reply::audio(bytes, mime_type)` | Audio |
| `Reply::structured(json)` | Structured data, with its text form |
| `.and(reply)` | Another piece after this one |
| `.with_structured(json)` | Structured data next to text you wrote yourself |
| `.with_meta(json)` | The result's `_meta`, for clients that read it |

If the tool always answers with the same shape, describe it with `.output(schema)`, a JSON Schema of an object. Clients can then rely on it.

### Tools that change something

Mark a tool that changes something with `.writes()`:

```rust
Tool::new("orders_note", "Adds a note to an order.").integer("id", "The order's ID.").writes()
```

Such tools aren't offered, and can't be called, unless `MCP_ALLOW_WRITES=true`. An agent that can only read can't break anything, so start there.

### Hints for clients

Clients use these to decide whether to ask the person before a call. They are hints: what protects your data is `MCP_ALLOW_WRITES` and your handler.

| | |
| --- | --- |
| `.writes()` | Changes something |
| `.destructive()` | Changes or deletes what is there, and can't be taken back. Counts as writing |
| `.only_adds()` | Writes, but changes and deletes nothing that is there. Counts as writing |
| `.idempotent()` | Calling it again with the same arguments does no more than the first call |
| `.closed_world()` | Works only with the application's own data, and reaches nothing outside, such as the web |
| `.meta(json)` | The tool's `_meta` |

### Offering something only sometimes

`.when(condition)` offers a tool, a prompt, or a resource only while the condition holds. It is asked each time agents list or call, so it can follow a feature flag:

```rust
Tool::new("orders_forecast", "Forecasts next week's orders.")
    .when(|| laravel::config::config().app.env != "production")
```

While it doesn't hold, the tool isn't listed and can't be called.

## Prompts

A prompt is a ready-made instruction a person picks in their client. In Claude Code it shows up as a slash command, `/mcp__app__orders_review`. The application fills it with what it knows:

```rust
use mcp::{Message, Prompt};

mcp::prompt(
    Prompt::new("orders_review", "Reviews the orders of a day for anything unusual.")
        .argument("day", "The day, as YYYY-MM-DD.")
        .optional_argument("focus", "What to look at first, such as refunds.")
        .handle(|arguments| async move {
            let day = arguments["day"].as_str().unwrap_or_default();
            let focus = arguments["focus"].as_str().unwrap_or("anything unusual");

            Ok(vec![Message::user(format!(
                "Call orders_count for {day}, compare it with the week before, and look for {focus}."
            ))])
        }),
);
```

A prompt's arguments are always texts. `Message::user(text)` is sent as the person's message; `Message::assistant(text)` reads as something the assistant already said, which sets the tone for what follows. `.title`, `.meta`, and `.when` work as they do for tools.

## Resources

A resource is something an agent can read as context: guidelines, a schema, a report.

```rust
use mcp::Resource;

mcp::resource(
    Resource::new("returns_policy", "How returns are handled, for answers to customers.")
        .mime_type("text/markdown")
        .handle(|_| async {
            tokio::fs::read_to_string("resources/docs/returns.md")
                .await
                .map_err(|error| error.to_string())
        }),
);
```

Its address is `app://resources/returns_policy` until `.uri("shop://policies/returns")` says otherwise. A handler answers with text (`String`, `&str`, or JSON, which is sent as text) or with bytes (`Vec<u8>`) for binary content such as an image; set the `mime_type` to match.

### Templates

With `{placeholders}` in its address, one resource stands for many:

```rust
mcp::resource(
    Resource::new("order", "One order, with its lines.")
        .uri("shop://orders/{id}")
        .mime_type("application/json")
        .handle(|asked| async move {
            let id: u64 = asked["id"]
                .as_str()
                .and_then(|id| id.parse().ok())
                .ok_or("An order's ID is a number.")?;

            order_as_json(id).await.map_err(|error| error.to_string())
        }),
);
```

The handler gets a JSON object with what stands in each placeholder, and the address that was asked for as `uri`. A placeholder stands for one part of a path: it is never empty and never holds a `/`. An agent chooses these values, so treat them like any input: parse them, and never build a file path from one.

| | |
| --- | --- |
| `.uri(address)` | The address, or a template with `{placeholders}` |
| `.mime_type(type)` | What kind of content it is. `text/plain` unless said |
| `.title(title)` | A name for people |
| `.for_the_user()`, `.for_the_assistant()` | Who it is meant for |
| `.priority(0.0..=1.0)` | How much it matters, from "may be left out" to "needed" |
| `.last_modified(time)` | When it last changed, as an ISO 8601 time |
| `.meta(json)`, `.when(condition)` | As for tools |

## Serving

### Standard input and output

`laravel mcp:serve` is what a client on your machine starts. It reads one JSON-RPC message per line and writes one answer per line. Nothing else may write to standard output while it runs: keep your logs on `stderr`, which is the default, or in files.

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

With `MCP_TOKEN` set, `POST /api/mcp` serves the same tools, prompts, and resources to clients that present the token:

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

For per-user access, put your own middleware in front of your own route and hand the message to the server:

```rust
use laravel::http::{Json, Response};
use serde_json::Value;

pub async fn handle(Json(message): Json<Value>) -> Response {
    let server = mcp::Server::new("Shop", false).instructions("Ask for one day at a time.");

    match server.answer(message).await {
        Some(answer) => Response::new(answer.to_string()).with_header("content-type", "application/json"),
        None => Response::new("").with_status(202),
    }
}
```

## Limits that protect the server

| | |
| --- | --- |
| Time | A tool, prompt, or resource gets `MCP_TIMEOUT_SECONDS` (60). After that it is stopped, and the agent is told. |
| Size | An answer holds `MCP_LARGEST_ANSWER` bytes at most (1 MiB). A larger one is replaced by a message that tells the agent to filter or page, instead of filling its context. |
| Panics | A handler that panics fails its own call. The agent gets a plain message, the log gets the details, and the server keeps answering. |
| Batches | One request holds 20 messages at most. |
| Log | Every tool call is logged with target `mcp`: the tool, whether it writes, whether it failed, and how long it took. Arguments aren't logged, since they may hold personal data. |

## Configuration

| Variable | Default | |
| --- | --- | --- |
| `MCP_TOKEN` | | The bearer token of the HTTP endpoint, at least 32 characters. Without one, there is no HTTP endpoint. |
| `MCP_ALLOW` | | The addresses and networks that may use the HTTP endpoint. Unset, the token alone decides. |
| `MCP_PATH` | `/mcp` | The endpoint's path under the API prefix. |
| `MCP_ALLOW_WRITES` | `false` | Whether tools that write are offered. |
| `MCP_INSTRUCTIONS` | | What the server is for and how to use it, in a few sentences. Clients hand it to the model when they connect. |
| `MCP_TIMEOUT_SECONDS` | `60` | How long a tool, prompt, or resource may take. |
| `MCP_LARGEST_ANSWER` | `1048576` | How many bytes one answer may hold. |

## Commands

| Command | |
| --- | --- |
| `mcp:install` | Writes the skills and adds the server for Claude Code, and for Cursor and VS Code if the application has their directory |
| `mcp:serve` | Serves over standard input and output |
| `mcp:tools` | Lists the tools, prompts, and resources, and whether they are offered |
| `mcp:inspector` | Opens the [MCP Inspector](https://modelcontextprotocol.io/docs/tools/inspector) on the application, to try everything by hand. Needs Node.js, and downloads the inspector with `npx` |

## Testing

`mcp::testing` calls tools, prompts, and resources the way an agent would, without a client or a token:

```rust
use serde_json::json;

#[laravel::test]
async fn orders_are_counted(_app: Application) {
    let answer = mcp::testing::tool("orders_count", json!({ "day": "2026-12-03" })).await;

    answer.assert_ok().assert_see("12");
    assert_eq!(answer.structured()["orders"], 12);
}

#[laravel::test]
async fn a_day_is_required(_app: Application) {
    mcp::testing::tool("orders_count", json!({}))
        .await
        .assert_has_errors()
        .assert_see("The argument `day` is required.");
}
```

| | |
| --- | --- |
| `testing::tool(name, arguments)` | Calls a tool. Tools that write can be called too |
| `testing::prompt(name, arguments)` | Gets a prompt |
| `testing::resource(uri)` | Reads a resource |
| `.assert_ok()`, `.assert_has_errors()` | Whether it worked |
| `.assert_see(text)`, `.assert_dont_see(text)` | What the answer's text holds |
| `.text()`, `.structured()`, `.result()` | The text, the structured data, the whole result |

The application has to be created first, so that its providers have registered what you call: take `app` in the test, even if you don't use it.

## Skills for packages

A package can ship instructions for coding agents, and `mcp:install` writes them into the application:

```rust
mcp::skill("orders", include_str!("../skills/orders/SKILL.md"));
```

## Coming from Laravel MCP for PHP

| Laravel MCP | Here |
| --- | --- |
| A `Tool` class with `handle` | `Tool::new(..).handle(..)`, registered with `mcp::register` |
| `schema()` with `$schema->string()` | `.text`, `.integer`, `.choice`, `.flag`, `.argument` |
| `$request->validate([..])` | Types and choices are checked for you; `handle_with` reads the arguments into your type |
| `outputSchema()` | `.output(schema)` |
| `#[Title]`, `#[IsReadOnly]`, `#[IsDestructive]`, `#[IsIdempotent]`, `#[IsOpenWorld]` | `.title`, `.writes`, `.destructive`, `.only_adds`, `.idempotent`, `.closed_world` |
| `shouldRegister()` | `.when(condition)` |
| `Response::text`, `error`, `image`, `audio`, `structured`, several responses | `Reply::text`, `error`, `image`, `audio`, `structured`, `.and` |
| `withMeta`, `$meta` | `.with_meta` on a reply, `.meta` on a tool, prompt, or resource |
| `Prompt` with `arguments()`, `asAssistant()` | `Prompt::new(..).argument(..)`, `Message::assistant` |
| `Resource`, `#[Uri]`, `#[MimeType]`, `HasUriTemplate` | `Resource::new(..).uri(..).mime_type(..)`, with `{placeholders}` for a template |
| `#[Audience]`, `#[Priority]`, `#[LastModified]` | `.for_the_user`, `.for_the_assistant`, `.priority`, `.last_modified` |
| `#[Instructions]` | `MCP_INSTRUCTIONS`, or `Server::instructions` |
| `Mcp::local`, `Mcp::web` | `mcp:serve`, and `POST /api/mcp` with `MCP_TOKEN` |
| `mcp:inspector` | `mcp:inspector` |
| `Server::tool(..)->assertOk()->assertSee(..)` | `mcp::testing::tool(..).await.assert_ok().assert_see(..)` |

What Laravel MCP has and this package doesn't:

- **Streaming answers and progress notifications.** Each call gets one answer.
- **OAuth and Sanctum.** The HTTP endpoint has one bearer token. For anything else, use your own route and middleware, as shown under [HTTP](#http).
- **The user in a handler.** A handler doesn't know who asked, and a condition gets no request.
- **Several servers.** An application has one server, which offers everything that is registered.

Sampling, elicitation, completion, and resource subscriptions aren't supported either.

## Troubleshooting

| What you see | Why |
| --- | --- |
| The client can't connect over standard input and output | Something else writes to standard output. Keep logs on `stderr` or in files |
| A tool isn't listed | It writes and `MCP_ALLOW_WRITES` is off, its `.when` condition doesn't hold, or its name isn't a plain one. `laravel mcp:tools` says which |
| `POST /api/mcp` answers `404` | `MCP_TOKEN` is unset or shorter than 32 characters, the token is wrong, or the address isn't in `MCP_ALLOW` |
| "It took longer than 60 seconds and was stopped." | Raise `MCP_TIMEOUT_SECONDS`, or let the tool answer with less |
| "The answer is larger than … bytes" | Give the tool a filter or a page argument, or raise `MCP_LARGEST_ANSWER` |
| A new tool doesn't show up in Claude Code | The server is started once per session. Restart it with `/mcp` |

## License

MIT. See [LICENSE.md](LICENSE.md).
