use laravel::config::{Config, Env};
use laravel::container::Registrar;
use laravel::foundation::ServiceProvider;

use crate::config::McpConfig;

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
        if config
            .token
            .as_deref()
            .is_some_and(|token| !token.trim().is_empty())
        {
            app.routing().api(move |route| {
                route.middleware(crate::http::authorize).group(|route| {
                    route.post(&config.path, crate::http::handle);
                });
            });
        }
    }
}
