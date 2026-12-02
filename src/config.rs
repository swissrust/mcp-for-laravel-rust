use laravel::config::Section;

/// The package's configuration, read from the `MCP_*` environment variables.
#[derive(Debug, Clone, Section)]
pub struct McpConfig {
    /// The token a client must present to use the HTTP endpoint. Without one, there is no HTTP
    /// endpoint, only `mcp:serve`.
    #[env("MCP_TOKEN")]
    pub token: Option<String>,
    /// The HTTP endpoint's path, under the API prefix: `/mcp` is `/api/mcp`.
    #[env("MCP_PATH", default = "/mcp".to_owned())]
    pub path: String,
    /// Whether tools that change something are offered. Off, agents can only read.
    #[env("MCP_ALLOW_WRITES", default = false)]
    pub allow_writes: bool,
}
