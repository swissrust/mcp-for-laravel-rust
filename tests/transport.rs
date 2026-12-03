//! The server over HTTP: who is let in, what a request has to say in its headers, answers on
//! a stream, and more than one endpoint.

use std::sync::Once;
use std::time::Duration;

use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use mcp::{Caller, Endpoint, McpServiceProvider, Tool};
use serde_json::{Value, json};

const TOKEN: &str = "main-token-main-token-main-token-main";
const SUPPORT: &str = "support-token-support-token-support";
const FINANCE: &str = "finance-token-finance-token-finance";
/// A token only the application's own function knows.
const USER: &str = "user-token-user-token-user-token-7";

const VERSION: &str = "io.modelcontextprotocol/protocolVersion";
const CAPABILITIES: &str = "io.modelcontextprotocol/clientCapabilities";

fn configured(envs: &[(&'static str, &'static str)]) -> Application {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        mcp::register(
            Tool::new("http_hours", "For everyone.").handle(|_| async { Ok(json!("9 to 5")) }),
        );
        mcp::register(
            Tool::new("http_refund", "For those who may refund.")
                .requires("orders.refund")
                .handle(|_| async {
                    Ok(json!({ "by": mcp::caller().map(|caller| caller.name().to_owned()) }))
                }),
        );
        mcp::register(
            Tool::new("http_import", "Reports how far it is.").handle(|_| async {
                mcp::progress(1.0, Some(2.0), "Half");
                tokio::time::sleep(Duration::from_millis(20)).await;
                mcp::progress(2.0, Some(2.0), "Done");
                Ok(json!("imported"))
            }),
        );
        mcp::register(
            Tool::new("desk_lookup", "For the support desk.")
                .handle(|_| async { Ok(json!("found")) }),
        );

        mcp::endpoint(
            Endpoint::new("desk")
                .only(["desk_*"])
                .instructions("For the support desk."),
        );
        mcp::endpoint(
            Endpoint::new("vault")
                .only(["http_refund"])
                .requires("orders.refund"),
        );
        mcp::authenticate_with(|token| async move {
            (token == USER).then(|| Caller::new("user-7").allow(["orders.refund"]))
        });
    });

    let tokens: &'static str =
        format!("support={SUPPORT}:orders.read, finance={FINANCE}:orders.*").leak();
    let mut all = vec![
        (
            "APP_KEY",
            "base64:AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=",
        ),
        ("APP_NAME", "Shop"),
        ("MCP_TOKEN", TOKEN),
        ("MCP_TOKENS", tokens),
    ];
    all.extend_from_slice(envs);

    Application::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_envs(all)
        .with_providers(|providers| {
            providers.add(McpServiceProvider);
        })
        .create()
}

fn create() -> Application {
    configured(&[])
}

fn with_authorization_servers() -> Application {
    configured(&[
        (
            "MCP_AUTHORIZATION_SERVERS",
            "https://auth.example.com/, https://login.example.org",
        ),
        ("MCP_SCOPES", "orders.read orders.refund"),
    ])
}

fn with_a_listed_origin() -> Application {
    configured(&[("MCP_ORIGINS", "https://claude.ai, https://app.example.com/")])
}

fn only_own_tokens() -> Application {
    Application::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_envs(vec![("MCP_HTTP", "true")])
        .with_providers(|providers| {
            providers.add(McpServiceProvider);
        })
        .create()
}

/// A request as clients of the stateless revision send it, with the headers that repeat what
/// the body says.
async fn modern(
    app: &Application,
    path: &str,
    token: &str,
    method: &str,
    mut params: Value,
) -> TestResponse {
    params["_meta"][VERSION] = json!("2026-07-28");
    params["_meta"][CAPABILITIES] = json!({});
    let name = params["name"]
        .as_str()
        .or(params["uri"].as_str())
        .unwrap_or_default()
        .to_owned();
    let message = json!({ "jsonrpc": "2.0", "id": 1, "method": method, "params": params });

    // The headers come after the body, which sets an `Accept` of its own.
    let mut request = app
        .post(path)
        .json(message)
        .header("authorization", format!("Bearer {token}"))
        .header("accept", "application/json, text/event-stream")
        .header("mcp-protocol-version", "2026-07-28")
        .header("mcp-method", method);
    if !name.is_empty() {
        request = request.header("mcp-name", name);
    }

    request.await
}

fn tools(response: &TestResponse) -> Vec<String> {
    response.json()["result"]["tools"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|tool| tool["name"].as_str().map(str::to_owned))
        .collect()
}

#[laravel::test(app = create)]
async fn every_token_is_somebody_with_abilities_of_their_own(app: Application) {
    let main = modern(&app, "/api/mcp", TOKEN, "tools/list", json!({})).await;
    let support = modern(&app, "/api/mcp", SUPPORT, "tools/list", json!({})).await;
    let finance = modern(&app, "/api/mcp", FINANCE, "tools/list", json!({})).await;
    let user = modern(&app, "/api/mcp", USER, "tools/list", json!({})).await;

    main.assert_ok();
    assert!(tools(&main).contains(&"http_refund".to_owned()));
    assert!(!tools(&support).contains(&"http_refund".to_owned()));
    assert!(tools(&support).contains(&"http_hours".to_owned()));
    assert!(tools(&finance).contains(&"http_refund".to_owned()));
    assert!(tools(&user).contains(&"http_refund".to_owned()));

    // A handler learns who called it.
    let by_finance = modern(
        &app,
        "/api/mcp",
        FINANCE,
        "tools/call",
        json!({ "name": "http_refund" }),
    )
    .await;
    let by_user = modern(
        &app,
        "/api/mcp",
        USER,
        "tools/call",
        json!({ "name": "http_refund" }),
    )
    .await;
    let by_support = modern(
        &app,
        "/api/mcp",
        SUPPORT,
        "tools/call",
        json!({ "name": "http_refund" }),
    )
    .await;
    assert_eq!(
        by_finance.json()["result"]["structuredContent"]["by"],
        "finance"
    );
    assert_eq!(
        by_user.json()["result"]["structuredContent"]["by"],
        "user-7"
    );
    assert_eq!(by_support.json()["error"]["code"], -32602);

    // Whoever has no token, or a wrong one, is told nothing: not even that there is a server.
    for token in ["", "guess", "main-token-main-token-main-token-maiX"] {
        modern(&app, "/api/mcp", token, "tools/list", json!({}))
            .await
            .assert_not_found();
    }
    app.post("/api/mcp")
        .json(json!({ "jsonrpc": "2.0", "id": 1, "method": "ping" }))
        .await
        .assert_not_found();
}

#[laravel::test(app = create)]
async fn a_stateless_request_says_in_its_headers_what_it_says_in_its_body(app: Application) {
    let call = json!({
        "jsonrpc": "2.0", "id": 1, "method": "tools/call",
        "params": { "name": "http_hours", "_meta": { VERSION: "2026-07-28", CAPABILITIES: {} } }
    });
    let send = async |headers: &[(&str, &str)]| {
        let mut request = app
            .post("/api/mcp")
            .header("authorization", format!("Bearer {TOKEN}"));
        for (name, value) in headers {
            request = request.header(name, value);
        }
        request.json(call.clone()).await
    };
    let all = [
        ("mcp-protocol-version", "2026-07-28"),
        ("mcp-method", "tools/call"),
        ("mcp-name", "http_hours"),
    ];

    let right = send(&all).await;
    right.assert_ok();
    assert_eq!(right.json()["result"]["resultType"], "complete");
    // A name that isn't plain text is sent encoded.
    let encoded = send(&[all[0], all[1], ("mcp-name", "=?base64?aHR0cF9ob3Vycw==?=")]).await;
    encoded.assert_ok();

    for headers in [
        &all[1..],
        &[all[0], all[2]][..],
        &all[..2],
        &[("mcp-protocol-version", "2025-06-18"), all[1], all[2]][..],
        &[all[0], ("mcp-method", "tools/list"), all[2]][..],
        &[all[0], all[1], ("mcp-name", "http_refund")][..],
    ] {
        let refused = send(headers).await;
        refused.assert_status(400);
        assert_eq!(refused.json()["error"]["code"], -32020, "{headers:?}");
        assert!(
            refused.json()["error"]["message"]
                .as_str()
                .unwrap()
                .starts_with("Header mismatch")
        );
    }
}

#[laravel::test(app = create)]
async fn mistakes_of_a_stateless_request_have_a_status_of_their_own(app: Application) {
    let unknown = modern(&app, "/api/mcp", TOKEN, "tools/invent", json!({})).await;
    unknown.assert_not_found();
    assert_eq!(unknown.json()["error"]["code"], -32601);

    let from_the_future = app
        .post("/api/mcp")
        .header("authorization", format!("Bearer {TOKEN}"))
        .header("mcp-protocol-version", "2099-01-01")
        .header("mcp-method", "tools/list")
        .json(json!({
            "jsonrpc": "2.0", "id": 1, "method": "tools/list",
            "params": { "_meta": { VERSION: "2099-01-01", CAPABILITIES: {} } }
        }))
        .await;
    from_the_future.assert_status(400);
    assert_eq!(from_the_future.json()["error"]["code"], -32022);
    assert_eq!(
        from_the_future.json()["error"]["data"]["supported"][0],
        "2026-07-28"
    );

    let without_capabilities = app
        .post("/api/mcp")
        .header("authorization", format!("Bearer {TOKEN}"))
        .json(json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list", "params": { "_meta": { VERSION: "2026-07-28" } } }))
        .await;
    without_capabilities.assert_status(400);
    assert_eq!(without_capabilities.json()["error"]["code"], -32602);

    // What a tool gets wrong is an answer, not a failed request.
    let unknown_tool = modern(
        &app,
        "/api/mcp",
        TOKEN,
        "tools/call",
        json!({ "name": "http_nothing" }),
    )
    .await;
    unknown_tool.assert_ok();
    assert_eq!(unknown_tool.json()["error"]["code"], -32602);

    let unreadable = app
        .post("/api/mcp")
        .header("authorization", format!("Bearer {TOKEN}"))
        .header("content-type", "application/json")
        .body("{ this isn't JSON")
        .await;
    unreadable.assert_status(400);
}

#[laravel::test(app = create)]
async fn clients_of_earlier_revisions_are_still_answered(app: Application) {
    let old = async |message: Value| {
        app.post("/api/mcp")
            .header("authorization", format!("Bearer {TOKEN}"))
            .header("mcp-protocol-version", "2025-06-18")
            .json(message)
            .await
    };

    let initialized = old(json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": { "protocolVersion": "2025-06-18" } })).await;
    initialized.assert_ok();
    assert_eq!(
        initialized.json()["result"]["protocolVersion"],
        "2025-06-18"
    );
    assert!(
        initialized.header("mcp-session-id").is_none(),
        "the server keeps no sessions"
    );
    old(json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }))
        .await
        .assert_status(202);
    let listed = old(json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list" })).await;
    assert!(tools(&listed).contains(&"http_hours".to_owned()));
    assert!(listed.json()["result"]["resultType"].is_null());

    // They ask for a stream of their own, or to end a session, which there isn't.
    for response in [
        app.get("/api/mcp")
            .header("authorization", format!("Bearer {TOKEN}"))
            .await,
        app.delete("/api/mcp")
            .header("authorization", format!("Bearer {TOKEN}"))
            .await,
    ] {
        response.assert_status(405);
        assert_eq!(response.header("allow"), Some("POST"));
    }
    app.get("/api/mcp").await.assert_not_found();

    let unknown_revision = app
        .post("/api/mcp")
        .header("authorization", format!("Bearer {TOKEN}"))
        .header("mcp-protocol-version", "1999-01-01")
        .json(json!({ "jsonrpc": "2.0", "id": 3, "method": "tools/list" }))
        .await;
    unknown_revision.assert_status(400);
}

#[laravel::test(app = with_a_listed_origin)]
async fn a_page_of_another_site_is_refused(app: Application) {
    let from = async |origin: &str| {
        app.post("/api/mcp")
            .header("authorization", format!("Bearer {TOKEN}"))
            .header("origin", origin)
            .json(json!({ "jsonrpc": "2.0", "id": 1, "method": "ping" }))
            .await
    };

    let attacker = from("https://attacker.example").await;
    attacker.assert_forbidden();
    assert!(attacker.json()["id"].is_null());
    from("https://claude.ai").await.assert_ok();
    from("https://app.example.com").await.assert_ok();
    from("https://claude.ai.attacker.example")
        .await
        .assert_forbidden();
    // No origin at all is a program, not a page: the token decides.
    app.post("/api/mcp")
        .header("authorization", format!("Bearer {TOKEN}"))
        .json(json!({ "jsonrpc": "2.0", "id": 1, "method": "ping" }))
        .await
        .assert_ok();
}

#[laravel::test(app = create)]
async fn progress_arrives_on_a_stream_before_the_answer(app: Application) {
    let streamed = modern(
        &app,
        "/api/mcp",
        TOKEN,
        "tools/call",
        json!({ "name": "http_import", "_meta": { "progressToken": "import-1" } }),
    )
    .await;

    streamed.assert_ok();
    assert!(
        streamed
            .header("content-type")
            .unwrap()
            .starts_with("text/event-stream"),
        "{:?}: {}",
        streamed.header("content-type"),
        streamed.text()
    );
    assert_eq!(streamed.header("x-accel-buffering"), Some("no"));
    let events: Vec<Value> = streamed
        .text()
        .split("\n\n")
        .filter_map(|event| event.strip_prefix("data: "))
        .map(|data| serde_json::from_str(data).unwrap())
        .collect();
    assert_eq!(events.len(), 3, "{}", streamed.text());
    assert_eq!(
        events[0]["params"],
        json!({ "progressToken": "import-1", "progress": 1.0, "total": 2.0, "message": "Half" })
    );
    assert_eq!(events[1]["method"], "notifications/progress");
    assert_eq!(events[2]["id"], 1);
    assert_eq!(events[2]["result"]["content"][0]["text"], "imported");

    // Without a token for progress, the answer is one JSON object as always.
    let plain = modern(
        &app,
        "/api/mcp",
        TOKEN,
        "tools/call",
        json!({ "name": "http_import" }),
    )
    .await;
    assert!(
        plain
            .header("content-type")
            .unwrap()
            .starts_with("application/json")
    );
    assert_eq!(plain.json()["result"]["content"][0]["text"], "imported");
}

#[laravel::test(app = create)]
async fn an_endpoint_is_a_server_of_its_own(app: Application) {
    let desk = modern(&app, "/api/mcp/desk", SUPPORT, "tools/list", json!({})).await;
    assert_eq!(tools(&desk), ["desk_lookup"]);
    let discovered = modern(&app, "/api/mcp/desk", SUPPORT, "server/discover", json!({})).await;
    assert_eq!(
        discovered.json()["result"]["instructions"],
        "For the support desk."
    );
    modern(
        &app,
        "/api/mcp/desk",
        SUPPORT,
        "tools/call",
        json!({ "name": "http_hours" }),
    )
    .await
    .assert_ok();
    let elsewhere = modern(
        &app,
        "/api/mcp/desk",
        SUPPORT,
        "tools/call",
        json!({ "name": "http_hours" }),
    )
    .await;
    assert_eq!(
        elsewhere.json()["error"]["code"],
        -32602,
        "a tool of another endpoint isn't here"
    );

    // An endpoint can be for some callers only. The others are told nothing.
    assert_eq!(
        tools(&modern(&app, "/api/mcp/vault", FINANCE, "tools/list", json!({})).await),
        ["http_refund"]
    );
    modern(&app, "/api/mcp/vault", SUPPORT, "tools/list", json!({}))
        .await
        .assert_not_found();
    modern(&app, "/api/mcp/nowhere", TOKEN, "tools/list", json!({}))
        .await
        .assert_not_found();

    let from_the_terminal = app.command("mcp:serve --endpoint nowhere").await;
    from_the_terminal.assert_failed();
}

#[laravel::test(app = with_authorization_servers)]
async fn clients_are_told_where_to_get_a_token(app: Application) {
    let without = app
        .post("/api/mcp")
        .json(json!({ "jsonrpc": "2.0", "id": 1, "method": "ping" }))
        .await;
    without.assert_unauthorized();
    let challenge = without.header("www-authenticate").expect("a challenge");
    assert!(
        challenge.starts_with("Bearer resource_metadata=\""),
        "{challenge}"
    );
    assert!(
        challenge.ends_with(
            r#"/.well-known/oauth-protected-resource/api/mcp", scope="orders.read orders.refund""#
        ),
        "{challenge}"
    );
    modern(
        &app,
        "/api/mcp",
        "an-unknown-token-an-unknown-token-00",
        "ping",
        json!({}),
    )
    .await
    .assert_unauthorized();

    // The document the challenge points at, at the address RFC 9728 gives it.
    for path in [
        "/.well-known/oauth-protected-resource/api/mcp",
        "/.well-known/oauth-protected-resource",
    ] {
        let document = app.get(path).await;
        document.assert_ok();
        let document = document.json();
        assert!(
            document["resource"].as_str().unwrap().ends_with("/api/mcp"),
            "{document}"
        );
        assert_eq!(
            document["authorization_servers"],
            json!(["https://auth.example.com", "https://login.example.org"])
        );
        assert_eq!(
            document["scopes_supported"],
            json!(["orders.read", "orders.refund"])
        );
        assert_eq!(document["bearer_methods_supported"], json!(["header"]));
    }
    app.get("/.well-known/oauth-protected-resource/api/elsewhere")
        .await
        .assert_not_found();

    // A token the application's own function knows is let in.
    modern(&app, "/api/mcp", USER, "ping", json!({}))
        .await
        .assert_ok();
    // A token that is known, but not enough for an endpoint, is told what is missing.
    let too_little = modern(&app, "/api/mcp/vault", SUPPORT, "ping", json!({})).await;
    too_little.assert_forbidden();
    let challenge = too_little.header("www-authenticate").unwrap();
    assert!(
        challenge.contains(r#"error="insufficient_scope""#)
            && challenge.contains(r#"scope="orders.refund""#),
        "{challenge}"
    );
}

#[laravel::test(app = create)]
async fn without_authorization_servers_there_is_no_document(app: Application) {
    app.get("/.well-known/oauth-protected-resource")
        .await
        .assert_not_found();
}

#[laravel::test(app = only_own_tokens)]
async fn the_endpoint_can_be_for_tokens_only_the_application_knows(app: Application) {
    modern(&app, "/api/mcp", USER, "ping", json!({}))
        .await
        .assert_ok();
    modern(&app, "/api/mcp", TOKEN, "ping", json!({}))
        .await
        .assert_not_found();
}
