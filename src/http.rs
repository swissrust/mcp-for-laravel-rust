use laravel::config::Section;
use laravel::http::{Json, Next, Request, Response, middleware};
use serde_json::Value;

use crate::config::McpConfig;
use crate::server::Server;

/// Lets a request through when it presents `MCP_TOKEN` as a bearer token.
#[middleware]
pub async fn authorize(
    config: Section<McpConfig>,
    request: Request,
    next: Next,
) -> laravel::Result<Response> {
    let token = config.token.as_deref().unwrap_or_default();
    if token.is_empty()
        || !request
            .bearer_token()
            .is_some_and(|presented| same(token, presented))
    {
        laravel::abort!(401);
    }

    Ok(next.run(request).await)
}

/// `POST /api/mcp`: answers one message, for clients that reach the application over HTTP.
pub async fn handle(config: Section<McpConfig>, Json(message): Json<Value>) -> Response {
    let server = Server::new(
        laravel::config::config().app.name.clone(),
        config.allow_writes,
    );

    match server.answer(message).await {
        Some(answer) => {
            Response::new(answer.to_string()).with_header("content-type", "application/json")
        }
        None => Response::new("").with_status(202),
    }
}

/// Compares without telling, by how long it takes, where the tokens differ.
fn same(expected: &str, presented: &str) -> bool {
    expected.len() == presented.len()
        && expected
            .bytes()
            .zip(presented.bytes())
            .fold(0, |difference, (a, b)| difference | (a ^ b))
            == 0
}
