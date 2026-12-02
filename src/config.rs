use laravel::config::Section;

/// The shortest `MCP_TOKEN` the HTTP endpoint accepts. Anything shorter can be guessed.
pub(crate) const SHORTEST_TOKEN: usize = 32;

/// The package's configuration, read from the `MCP_*` environment variables.
#[derive(Clone, Section)]
pub struct McpConfig {
    /// The token a client must present to use the HTTP endpoint: at least 32 random characters.
    /// Without one, or with a shorter one, there is no HTTP endpoint, only `mcp:serve`.
    #[env("MCP_TOKEN")]
    pub token: Option<String>,
    /// The addresses and networks that may use the HTTP endpoint, separated by commas, such as
    /// `203.0.113.7, 10.0.0.0/8`. Unset, the token alone decides.
    #[env("MCP_ALLOW")]
    pub allow: Option<String>,
    /// The HTTP endpoint's path, under the API prefix: `/mcp` is `/api/mcp`.
    #[env("MCP_PATH", default = "/mcp".to_owned())]
    pub path: String,
    /// Whether tools that change something are offered. Off, agents can only read.
    #[env("MCP_ALLOW_WRITES", default = false)]
    pub allow_writes: bool,
}

/// The configuration holds secrets, so its debug form names none of its values.
impl std::fmt::Debug for McpConfig {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.debug_struct("McpConfig").finish_non_exhaustive()
    }
}
