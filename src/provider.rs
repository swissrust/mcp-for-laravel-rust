use laravel::config::{Config, Env};
use laravel::container::Registrar;
use laravel::foundation::ServiceProvider;

use crate::config::{McpConfig, SHORTEST_TOKEN};

/// Registers the `mcp:serve` and `mcp:tools` commands, and with `MCP_TOKEN` set, the HTTP
/// endpoint.
///
/// ```no_run
/// use laravel::Application;
///
/// Application::configure().with_providers(|providers| {
///     providers.add(mcp::McpServiceProvider);
/// });
/// ```
pub struct McpServiceProvider;

impl ServiceProvider for McpServiceProvider {
    fn config(&self, config: &mut Config, env: &Env) {
        config.discover(env!("CARGO_CRATE_NAME"), env);
    }

    fn register(&self, app: &mut Registrar) {
        app.discover(env!("CARGO_CRATE_NAME"));
        crate::skill("mcp", include_str!("../skills/mcp/SKILL.md"));

        let config = app.config().section::<McpConfig>().clone();
        let token = config.token.as_deref().unwrap_or_default().trim().len();
        if (1..SHORTEST_TOKEN).contains(&token) {
            tracing::warn!(
                target: "mcp",
                "MCP_TOKEN is shorter than {SHORTEST_TOKEN} characters, which can be guessed. The HTTP endpoint stays off."
            );
        }
        if token >= SHORTEST_TOKEN {
            app.routing().api(move |route| {
                route.middleware(crate::http::authorize).group(|route| {
                    route.post(&config.path, crate::http::handle);
                });
            });
        }
    }
}
