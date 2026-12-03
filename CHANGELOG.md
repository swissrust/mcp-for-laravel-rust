# Changelog

## 1.1.1

- Fixed: since 1.1.0, a handler ran outside the application's context, so a tool that reached the container, the configuration, or the database failed with "It failed unexpectedly". Handlers run inside the application again. Update from 1.1.0.

## 1.1.0

Everything from 1.0 works as it did. New:

**Prompts and resources**

- `mcp::prompt` offers a `Prompt`: a ready-made instruction with arguments, which a person picks in their client.
- `mcp::resource` offers a `Resource`: something an agent reads as context, as text or as bytes. With `{placeholders}` in its address it is a template for many.
- The server tells clients what it is for with `MCP_INSTRUCTIONS`.

**Tools**

- A handler can answer with a `Reply`: several pieces, images, audio, structured data next to its own text, and metadata. JSON and texts still work.
- `handle_with` reads the arguments into a type of yours.
- New arguments: `integer`, `optional_integer`, `choice`, `optional_choice`.
- Arguments are checked against their type and their choices before the handler runs. Before, only missing arguments were found.
- `title`, `output` for the shape of the answer, `meta`, and the hints `destructive`, `only_adds`, `idempotent`, and `closed_world`.
- `when` offers a tool, prompt, or resource only while a condition holds.

**Protection**

- A handler is stopped after `MCP_TIMEOUT_SECONDS` (60).
- An answer larger than `MCP_LARGEST_ANSWER` (1 MiB) is replaced by a message that tells the agent to ask for less.
- A handler that panics fails its own call, not the server.
- Every tool call is logged with target `mcp`: the tool, whether it writes, whether it failed, and how long it took.
- A tool whose name clients wouldn't accept isn't registered, and the log says so.

**Working with it**

- `mcp::testing` calls tools, prompts, and resources in tests, with `assert_ok`, `assert_has_errors`, and `assert_see`.
- `mcp:inspector` opens the MCP Inspector on the application.
- `mcp:install` also sets up Cursor and VS Code when the application has their directory.
- `mcp:tools` lists prompts and resources too.
- The server speaks protocol version `2025-11-25` as well.

## 1.0.1

Hardening from an audit of the package, and the first version numbered as stable. The audit found no vulnerability here.

- A request holds 20 messages at most. Before, one request could start any number of tool calls.
- `mcp:install` skips a skill whose name isn't a plain one, and leaves a `.mcp.json` alone that isn't a JSON object instead of panicking.
- `McpConfig` no longer shows the token in its debug form.

## 0.1.1

- The HTTP endpoint needs an `MCP_TOKEN` of at least 32 characters. With a shorter one it stays off, and a warning is logged.
- `MCP_ALLOW` limits the HTTP endpoint to addresses and networks.
- A refused request gets a `404` instead of a `401`, and is logged with its address.

## 0.1.0

- `mcp::register` offers a `Tool` to AI agents: a name, a description, arguments, and a handler that runs inside the application.
- `mcp:serve` serves the tools over standard input and output, for Claude Code and other local clients.
- `POST /api/mcp` serves them over HTTP when `MCP_TOKEN` is set.
- Tools marked with `.writes()` are only offered with `MCP_ALLOW_WRITES=true`.
- `mcp:install` writes the registered agent skills to `.agents/skills` and adds the server to `.mcp.json`.
- `mcp:tools` lists the tools.
