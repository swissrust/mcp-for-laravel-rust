# Changelog

## 0.1.0

- `mcp::register` offers a `Tool` to AI agents: a name, a description, arguments, and a handler that runs inside the application.
- `mcp:serve` serves the tools over standard input and output, for Claude Code and other local clients.
- `POST /api/mcp` serves them over HTTP when `MCP_TOKEN` is set.
- Tools marked with `.writes()` are only offered with `MCP_ALLOW_WRITES=true`.
- `mcp:install` writes the registered agent skills to `.agents/skills` and adds the server to `.mcp.json`.
- `mcp:tools` lists the tools.
