use std::net::IpAddr;

use laravel::config::Section;
use laravel::http::{Json, Next, Request, Response, middleware};
use serde_json::Value;

use crate::config::{McpConfig, SHORTEST_TOKEN};
use crate::server::Server;

/// Lets a request through when it comes from an allowed address and presents `MCP_TOKEN` as a
/// bearer token. Everyone else gets a 404, which doesn't tell them that there is an endpoint.
#[middleware]
pub async fn authorize(
    config: Section<McpConfig>,
    request: Request,
    next: Next,
) -> laravel::Result<Response> {
    let token = config.token.as_deref().unwrap_or_default().trim();
    let from_allowed = config
        .allow
        .as_deref()
        .is_none_or(|allowed| is_within(request.ip(), allowed));
    let presented = request
        .bearer_token()
        .is_some_and(|presented| same(token, presented));

    if token.len() < SHORTEST_TOKEN || !from_allowed || !presented {
        tracing::warn!(target: "mcp", ip = %request.ip(), from_allowed, "refused");
        laravel::abort!(404);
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
        Some(answer) => Response::new(answer.to_string())
            .with_header("content-type", "application/json")
            .with_header("cache-control", "no-store"),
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

/// Whether an address is one of the addresses or in one of the networks of a list. An entry
/// that can't be read allows nobody.
fn is_within(ip: IpAddr, allowed: &str) -> bool {
    allowed
        .split(',')
        .map(str::trim)
        .filter(|entry| !entry.is_empty())
        .any(|entry| {
            let (network, prefix) = match entry.split_once('/') {
                Some((network, prefix)) => (network, prefix.parse::<u32>().ok()),
                None => (entry, Some(128)),
            };
            let (Ok(network), Some(prefix)) = (network.parse::<IpAddr>(), prefix) else {
                return false;
            };

            match (ip, network) {
                (IpAddr::V4(ip), IpAddr::V4(network)) => {
                    let prefix = prefix.min(32);
                    let mask = if prefix == 0 {
                        0
                    } else {
                        u32::MAX << (32 - prefix)
                    };
                    u32::from(ip) & mask == u32::from(network) & mask
                }
                (IpAddr::V6(ip), IpAddr::V6(network)) => {
                    let prefix = prefix.min(128);
                    let mask = if prefix == 0 {
                        0
                    } else {
                        u128::MAX << (128 - prefix)
                    };
                    u128::from(ip) & mask == u128::from(network) & mask
                }
                _ => false,
            }
        })
}

#[cfg(test)]
mod tests {
    use super::is_within;

    #[test]
    fn addresses_are_matched_against_addresses_and_networks() {
        let ip = |text: &str| text.parse().expect("an address");

        assert!(is_within(ip("203.0.113.7"), "198.51.100.1, 203.0.113.7"));
        assert!(is_within(ip("10.1.2.3"), "10.0.0.0/8"));
        assert!(!is_within(ip("11.1.2.3"), "10.0.0.0/8"));
        assert!(is_within(ip("2001:db8::1"), "2001:db8::/32"));
        assert!(!is_within(ip("203.0.113.7"), "2001:db8::/32"));
        assert!(!is_within(ip("203.0.113.7"), "nonsense, 203.0.113.0/x"));
        assert!(!is_within(ip("203.0.113.7"), ""));
    }
}
