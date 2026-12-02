use laravel::testing::prelude::*;
use mcp::{McpServiceProvider, Server, Tool};
use serde_json::{Value, json};

fn configured(envs: &[(&'static str, &'static str)]) -> Application {
    let mut all = vec![
        (
            "APP_KEY",
            "base64:AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=",
        ),
        ("APP_NAME", "Shop"),
    ];
    all.extend_from_slice(envs);

    mcp::register(
        Tool::new("orders_count", "How many orders were placed on a day.")
            .text("day", "The day, as YYYY-MM-DD.")
            .handle(
                |arguments| async move { Ok(json!({ "day": arguments["day"], "orders": 12 })) },
            ),
    );
    mcp::register(
        Tool::new("orders_cancel", "Cancels an order.")
            .number("id", "The order's ID.")
            .writes()
            .handle(|arguments| async move {
                match arguments["id"].as_i64() {
                    Some(7) => Ok(json!("Order 7 is cancelled.")),
                    _ => Err("There is no such order.".to_owned()),
                }
            }),
    );

    Application::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_envs(all)
        .with_providers(|providers| {
            providers.add(McpServiceProvider);
        })
        .create()
}

fn create() -> Application {
    configured(&[("MCP_TOKEN", "secret-secret-secret-secret-secret")])
}

fn writable() -> Application {
    configured(&[
        ("MCP_TOKEN", "secret-secret-secret-secret-secret"),
        ("MCP_ALLOW_WRITES", "true"),
    ])
}

fn local_only() -> Application {
    configured(&[])
}

fn call(id: u64, name: &str, arguments: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "method": "tools/call", "params": { "name": name, "arguments": arguments } })
}

async fn ask(app: &Application, message: Value) -> Value {
    app.post("/api/mcp")
        .header("authorization", "Bearer secret-secret-secret-secret-secret")
        .json(&message)
        .await
        .assert_ok()
        .json()
}

#[laravel::test(app = create)]
async fn the_server_introduces_itself(app: Application) {
    let answer = ask(
        &app,
        json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": { "protocolVersion": "2025-03-26" } }),
    )
    .await;

    assert_eq!(answer["id"], 1);
    assert_eq!(answer["result"]["protocolVersion"], "2025-03-26");
    assert_eq!(answer["result"]["serverInfo"]["name"], "Shop");
    assert!(answer["result"]["capabilities"]["tools"].is_object());
}

#[laravel::test(app = create)]
async fn tools_that_read_are_listed_with_their_arguments(app: Application) {
    let answer = ask(
        &app,
        json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list" }),
    )
    .await;
    let tools = answer["result"]["tools"].as_array().expect("tools");

    assert_eq!(tools.len(), 1, "the tool that writes isn't offered");
    assert_eq!(tools[0]["name"], "orders_count");
    assert_eq!(
        tools[0]["inputSchema"]["properties"]["day"]["type"],
        "string"
    );
    assert_eq!(tools[0]["inputSchema"]["required"], json!(["day"]));
    assert_eq!(tools[0]["annotations"]["readOnlyHint"], true);
}

#[laravel::test(app = create)]
async fn a_tool_is_called(app: Application) {
    let answer = ask(
        &app,
        call(3, "orders_count", json!({ "day": "2026-12-02" })),
    )
    .await;

    assert_eq!(answer["result"]["isError"], false);
    assert_eq!(
        answer["result"]["structuredContent"],
        json!({ "day": "2026-12-02", "orders": 12 })
    );
    assert!(
        answer["result"]["content"][0]["text"]
            .as_str()
            .expect("text")
            .contains("\"orders\": 12")
    );
}

#[laravel::test(app = create)]
async fn a_missing_argument_is_told_to_the_agent(app: Application) {
    let answer = ask(&app, call(4, "orders_count", json!({}))).await;

    assert_eq!(answer["result"]["isError"], true);
    assert_eq!(
        answer["result"]["content"][0]["text"],
        "The argument `day` is required."
    );
}

#[laravel::test(app = create)]
async fn a_tool_that_writes_cant_be_called_while_writes_are_off(app: Application) {
    let answer = ask(&app, call(5, "orders_cancel", json!({ "id": 7 }))).await;

    assert_eq!(answer["error"]["code"], -32602);
}

#[laravel::test(app = writable)]
async fn with_writes_allowed_a_tool_that_writes_works_and_reports_what_went_wrong(
    app: Application,
) {
    let done = ask(&app, call(6, "orders_cancel", json!({ "id": 7 }))).await;
    let failed = ask(&app, call(7, "orders_cancel", json!({ "id": 8 }))).await;

    assert_eq!(
        done["result"]["content"][0]["text"],
        "Order 7 is cancelled."
    );
    assert_eq!(failed["result"]["isError"], true);
    assert_eq!(
        failed["result"]["content"][0]["text"],
        "There is no such order."
    );
}

#[laravel::test(app = create)]
async fn a_notification_gets_no_answer_and_an_unknown_method_an_error(app: Application) {
    app.post("/api/mcp")
        .header("authorization", "Bearer secret-secret-secret-secret-secret")
        .json(json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }))
        .await
        .assert_status(202);

    let answer = ask(
        &app,
        json!({ "jsonrpc": "2.0", "id": 8, "method": "resources/list" }),
    )
    .await;
    assert_eq!(answer["error"]["code"], -32601);
}

#[laravel::test(app = create)]
async fn the_endpoint_needs_the_token(app: Application) {
    let message = json!({ "jsonrpc": "2.0", "id": 1, "method": "ping" });

    app.post("/api/mcp").json(&message).await.assert_not_found();
    app.post("/api/mcp")
        .header("authorization", "Bearer wrong")
        .json(&message)
        .await
        .assert_not_found();
}

#[laravel::test(app = local_only)]
async fn without_a_token_there_is_no_endpoint(app: Application) {
    app.post("/api/mcp")
        .json(json!({ "jsonrpc": "2.0", "id": 1, "method": "ping" }))
        .await
        .assert_not_found();
}

#[laravel::test(app = local_only)]
async fn a_line_is_answered_as_stdio_clients_send_them(_app: Application) {
    let server = Server::new("Shop", false);

    let pong = server
        .answer_line(r#"{"jsonrpc":"2.0","id":"a","method":"ping"}"#)
        .await
        .expect("answer");
    let broken = server.answer_line("{nope").await.expect("answer");
    let silent = server
        .answer_line(r#"{"jsonrpc":"2.0","method":"notifications/cancelled"}"#)
        .await;

    assert_eq!(
        serde_json::from_str::<Value>(&pong).expect("JSON"),
        json!({ "jsonrpc": "2.0", "id": "a", "result": {} })
    );
    assert!(!pong.contains('\n'), "one answer is one line");
    assert!(broken.contains("-32700"));
    assert_eq!(silent, None);
}

#[laravel::test(app = create)]
async fn the_tools_are_listed_on_the_command_line(app: Application) {
    let listed = app.command("mcp:tools").await;

    listed.assert_successful();
    listed.assert_output_contains("orders_count");
    listed.assert_output_contains("MCP_ALLOW_WRITES");
}

fn installable() -> Application {
    let base = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("install");
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(&base).expect("directory");
    std::fs::write(
        base.join(".mcp.json"),
        r#"{"mcpServers":{"other":{"command":"other"}}}"#,
    )
    .expect("file");
    mcp::skill(
        "orders",
        "---\nname: orders\ndescription: Works with orders.\n---\n\n# Orders\n",
    );

    Application::configure()
        .for_testing(base.to_str().expect("path"))
        .with_envs([(
            "APP_KEY",
            "base64:AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=",
        )])
        .with_providers(|providers| {
            providers.add(McpServiceProvider);
        })
        .create()
}

#[laravel::test(app = installable)]
async fn installing_writes_the_skills_and_adds_the_server_for_claude_code(app: Application) {
    let base = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("install");

    app.command("mcp:install").await.assert_successful();

    let skill =
        std::fs::read_to_string(base.join(".agents/skills/orders/SKILL.md")).expect("skill");
    let settings: Value =
        serde_json::from_slice(&std::fs::read(base.join(".mcp.json")).expect("settings"))
            .expect("JSON");
    assert!(skill.contains("# Orders"));
    assert_eq!(
        settings["mcpServers"]["app"]["args"],
        json!(["run", "--quiet", "--", "mcp:serve"])
    );
    assert_eq!(
        settings["mcpServers"]["other"]["command"], "other",
        "what was there stays"
    );
}

fn with_a_short_token() -> Application {
    configured(&[("MCP_TOKEN", "short")])
}

#[laravel::test(app = with_a_short_token)]
async fn a_token_that_can_be_guessed_opens_no_endpoint(app: Application) {
    app.post("/api/mcp")
        .header("authorization", "Bearer short")
        .json(json!({ "jsonrpc": "2.0", "id": 1, "method": "ping" }))
        .await
        .assert_not_found();
}

fn for_the_office() -> Application {
    configured(&[
        ("MCP_TOKEN", "secret-secret-secret-secret-secret"),
        ("MCP_ALLOW", "203.0.113.0/24"),
    ])
}

#[laravel::test(app = for_the_office)]
async fn the_endpoint_can_be_limited_to_addresses(app: Application) {
    let ping = || json!({ "jsonrpc": "2.0", "id": 1, "method": "ping" });
    let token = "Bearer secret-secret-secret-secret-secret";

    app.post("/api/mcp")
        .header("authorization", token)
        .with_ip([203, 0, 113, 9])
        .json(ping())
        .await
        .assert_ok();
    app.post("/api/mcp")
        .header("authorization", token)
        .with_ip([198, 51, 100, 9])
        .json(ping())
        .await
        .assert_not_found();
}
