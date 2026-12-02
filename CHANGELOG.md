# Changelog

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
