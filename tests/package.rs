use laravel::testing::prelude::*;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use mcp::{McpServiceProvider, Message, Prompt, Reply, Resource, Server, Tool};
use serde::Deserialize;
use serde_json::{Value, json};

static BETA: AtomicBool = AtomicBool::new(false);

#[derive(Deserialize)]
struct Refund {
    order: u64,
    reason: Option<String>,
}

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

    mcp::register(
        Tool::new("orders_refund", "Refunds an order.")
            .title("Refund an order")
            .integer("order", "The order's ID.")
            .optional_choice("reason", "Why.", &["damaged", "late"])
            .output(
                json!({ "type": "object", "properties": { "refunded": { "type": "integer" } } }),
            )
            .destructive()
            .idempotent()
            .closed_world()
            .meta(json!({ "team": "orders" }))
            .handle_with(|refund: Refund| async move {
                Ok(json!({ "refunded": refund.order, "reason": refund.reason }))
            }),
    );
    mcp::register(
        Tool::new("orders_chart", "Charts the orders of a week.").handle(|_| async {
            Ok(Reply::text("Orders, week 49")
                .and(Reply::image(b"png", "image/png"))
                .with_structured(json!({ "week": 49 }))
                .with_meta(json!({ "cached": true })))
        }),
    );
    mcp::register(
        Tool::new("orders_export", "Exports every order.")
            .handle(|_| async { Ok("x".repeat(5000)) }),
    );
    mcp::register(Tool::new("orders_panic", "Fails.").handle(|_| async {
        if true {
            panic!("a bug in a handler");
        }
        Ok("")
    }));
    mcp::register(
        Tool::new("orders_wait", "Never answers.").handle(|_| async {
            tokio::time::sleep(Duration::from_secs(600)).await;
            Ok("")
        }),
    );
    mcp::register(
        Tool::new("orders_beta", "Only with the beta on.")
            .when(|| BETA.load(Ordering::Relaxed))
            .handle(|_| async { Ok("beta") }),
    );
    mcp::register(Tool::new("not a name", "Has a name no client accepts."));
    mcp::register(
        Tool::new(
            "app_name",
            "The application's name, from its configuration.",
        )
        .handle(|_| async { Ok(laravel::config::config().app.name.clone()) }),
    );

    mcp::prompt(
        Prompt::new(
            "orders_review",
            "Reviews the orders of a day for anything unusual.",
        )
        .title("Review a day's orders")
        .argument("day", "The day, as YYYY-MM-DD.")
        .optional_argument("tone", "How to write.")
        .handle(|arguments| async move {
            let day = arguments["day"].as_str().unwrap_or_default();

            Ok(vec![
                Message::assistant("I review orders carefully."),
                Message::user(format!("Look at the orders of {day}.")),
            ])
        }),
    );

    mcp::resource(
        Resource::new("returns_policy", "How returns are handled.")
            .title("Returns policy")
            .mime_type("text/markdown")
            .for_the_assistant()
            .priority(0.8)
            .last_modified("2026-12-03T09:00:00Z")
            .handle(|_| async { Ok("# Returns\n\nWithin 30 days.") }),
    );
    mcp::resource(
        Resource::new("order", "One order.")
            .uri("shop://orders/{id}")
            .handle(|asked| async move {
                match asked["id"].as_str() {
                    Some("7") => Ok(format!("Order 7, asked as {}", asked["uri"])),
                    _ => Err("There is no such order.".to_owned()),
                }
            }),
    );
    mcp::resource(
        Resource::new("logo", "The shop's logo.")
            .uri("shop://logo")
            .mime_type("image/png")
            .handle(|_| async { Ok(b"png".to_vec()) }),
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
    let names: Vec<&str> = tools
        .iter()
        .filter_map(|tool| tool["name"].as_str())
        .collect();
    let count = tools
        .iter()
        .find(|tool| tool["name"] == "orders_count")
        .expect("the tool");

    assert!(
        !names.contains(&"orders_cancel"),
        "a tool that writes isn't offered"
    );
    assert!(!names.contains(&"orders_refund"), "nor one that destroys");
    assert!(
        !names.contains(&"not a name"),
        "nor one with a name no client accepts"
    );
    assert_eq!(count["inputSchema"]["properties"]["day"]["type"], "string");
    assert_eq!(count["inputSchema"]["required"], json!(["day"]));
    assert_eq!(count["annotations"], json!({ "readOnlyHint": true }));
    assert!(count.get("title").is_none());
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
        json!({ "jsonrpc": "2.0", "id": 8, "method": "completion/complete" }),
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
    std::fs::create_dir_all(base.join(".cursor")).expect("directory");
    std::fs::create_dir_all(base.join(".vscode")).expect("directory");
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

    let read = |file: &str| -> Value {
        serde_json::from_slice(&std::fs::read(base.join(file)).expect("settings")).expect("JSON")
    };
    assert_eq!(
        read(".cursor/mcp.json")["mcpServers"]["app"]["command"],
        "cargo"
    );
    assert_eq!(read(".vscode/mcp.json")["servers"]["app"]["type"], "stdio");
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

#[laravel::test(app = writable)]
async fn a_tool_is_described_with_its_title_its_hints_and_what_it_answers(app: Application) {
    let answer = ask(
        &app,
        json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list" }),
    )
    .await;
    let refund = answer["result"]["tools"]
        .as_array()
        .expect("tools")
        .iter()
        .find(|tool| tool["name"] == "orders_refund")
        .expect("the tool")
        .clone();

    assert_eq!(refund["title"], "Refund an order");
    assert_eq!(
        refund["annotations"],
        json!({ "readOnlyHint": false, "destructiveHint": true, "idempotentHint": true, "openWorldHint": false })
    );
    assert_eq!(
        refund["outputSchema"]["properties"]["refunded"]["type"],
        "integer"
    );
    assert_eq!(
        refund["inputSchema"]["properties"]["reason"]["enum"],
        json!(["damaged", "late"])
    );
    assert_eq!(refund["_meta"]["team"], "orders");
}

#[laravel::test(app = writable)]
async fn arguments_are_read_into_a_type_and_checked_before_the_handler_runs(_app: Application) {
    let refunded =
        mcp::testing::tool("orders_refund", json!({ "order": 7, "reason": "late" })).await;
    refunded.assert_ok();
    assert_eq!(
        refunded.structured(),
        &json!({ "refunded": 7, "reason": "late" })
    );

    mcp::testing::tool("orders_refund", json!({ "order": "7" }))
        .await
        .assert_has_errors()
        .assert_see("The argument `order` must be a whole number.");
    mcp::testing::tool("orders_refund", json!({ "order": 7.5 }))
        .await
        .assert_see("must be a whole number");
    mcp::testing::tool("orders_refund", json!({ "order": 7, "reason": "bored" }))
        .await
        .assert_has_errors()
        .assert_see("must be one of \"damaged\", \"late\"");
    mcp::testing::tool("orders_count", json!({ "day": 20261203 }))
        .await
        .assert_see("The argument `day` must be a text.");
    mcp::testing::tool("orders_count", json!(["2026-12-03"]))
        .await
        .assert_see("The arguments must be a JSON object.");
}

#[laravel::test(app = create)]
async fn a_tool_answers_with_several_contents(_app: Application) {
    let answer = mcp::testing::tool("orders_chart", json!({})).await;
    let result = answer.assert_ok().result();

    assert_eq!(
        result["content"][0],
        json!({ "type": "text", "text": "Orders, week 49" })
    );
    assert_eq!(
        result["content"][1],
        json!({ "type": "image", "data": "cG5n", "mimeType": "image/png" })
    );
    assert_eq!(result["structuredContent"], json!({ "week": 49 }));
    assert_eq!(result["_meta"], json!({ "cached": true }));
}

#[laravel::test(app = create)]
async fn a_handler_that_panics_or_never_finishes_doesnt_take_the_server_down(_app: Application) {
    let server = Server::new("Shop", false).timeout(Duration::from_millis(50));

    let panicked = server
        .answer(call(1, "orders_panic", json!({})))
        .await
        .expect("answer");
    let stopped = server
        .answer(call(2, "orders_wait", json!({})))
        .await
        .expect("answer");
    let pong = server
        .answer(json!({ "jsonrpc": "2.0", "id": 3, "method": "ping" }))
        .await
        .expect("answer");

    assert_eq!(panicked["result"]["isError"], true);
    assert!(
        !panicked["result"]["content"][0]["text"]
            .as_str()
            .expect("text")
            .contains("a bug in a handler"),
        "what went wrong inside stays in the log"
    );
    assert_eq!(stopped["result"]["isError"], true);
    assert!(
        stopped["result"]["content"][0]["text"]
            .as_str()
            .expect("text")
            .contains("was stopped")
    );
    assert_eq!(pong["result"], json!({}));
}

#[laravel::test(app = create)]
async fn an_answer_that_is_too_large_is_replaced_by_a_hint(_app: Application) {
    let server = Server::new("Shop", false).largest_answer(1000);

    let export = server
        .answer(call(1, "orders_export", json!({})))
        .await
        .expect("answer");
    let logo = server
        .largest_answer(2)
        .answer(json!({ "jsonrpc": "2.0", "id": 2, "method": "resources/read", "params": { "uri": "shop://logo" } }))
        .await
        .expect("answer");

    assert_eq!(export["result"]["isError"], true);
    assert!(
        export["result"]["content"][0]["text"]
            .as_str()
            .expect("text")
            .contains("larger than 1000 bytes")
    );
    assert_eq!(logo["error"]["code"], -32603);
}

#[laravel::test(app = create)]
async fn a_tool_is_only_offered_while_its_condition_holds(app: Application) {
    let listed = |answer: Value| {
        answer["result"]["tools"]
            .as_array()
            .expect("tools")
            .iter()
            .any(|tool| tool["name"] == "orders_beta")
    };
    let list = || json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list" });

    assert!(!listed(ask(&app, list()).await));
    assert_eq!(
        ask(&app, call(2, "orders_beta", json!({}))).await["error"]["code"],
        -32602
    );

    BETA.store(true, Ordering::Relaxed);
    let on = listed(ask(&app, list()).await);
    let called = ask(&app, call(3, "orders_beta", json!({}))).await;
    BETA.store(false, Ordering::Relaxed);

    assert!(on);
    assert_eq!(called["result"]["content"][0]["text"], "beta");
}

fn with_instructions() -> Application {
    configured(&[
        ("MCP_TOKEN", "secret-secret-secret-secret-secret"),
        ("MCP_INSTRUCTIONS", "Ask for one day at a time."),
    ])
}

#[laravel::test(app = with_instructions)]
async fn the_server_tells_what_it_offers_and_how_to_use_it(app: Application) {
    let answer = ask(
        &app,
        json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": { "protocolVersion": "2025-11-25" } }),
    )
    .await;

    assert_eq!(answer["result"]["protocolVersion"], "2025-11-25");
    assert_eq!(
        answer["result"]["instructions"],
        "Ask for one day at a time."
    );
    assert!(answer["result"]["capabilities"]["prompts"].is_object());
    assert!(answer["result"]["capabilities"]["resources"].is_object());
}

#[laravel::test(app = create)]
async fn a_prompt_is_listed_and_written_with_its_arguments(app: Application) {
    let listed = ask(
        &app,
        json!({ "jsonrpc": "2.0", "id": 1, "method": "prompts/list" }),
    )
    .await;
    let got = ask(
        &app,
        json!({ "jsonrpc": "2.0", "id": 2, "method": "prompts/get", "params": { "name": "orders_review", "arguments": { "day": "2026-12-03" } } }),
    )
    .await;

    assert_eq!(
        listed["result"]["prompts"],
        json!([{
            "name": "orders_review",
            "title": "Review a day's orders",
            "description": "Reviews the orders of a day for anything unusual.",
            "arguments": [
                { "name": "day", "description": "The day, as YYYY-MM-DD.", "required": true },
                { "name": "tone", "description": "How to write.", "required": false },
            ],
        }])
    );
    assert_eq!(
        got["result"]["messages"],
        json!([
            { "role": "assistant", "content": { "type": "text", "text": "I review orders carefully." } },
            { "role": "user", "content": { "type": "text", "text": "Look at the orders of 2026-12-03." } },
        ])
    );

    mcp::testing::prompt("orders_review", json!({}))
        .await
        .assert_has_errors()
        .assert_see("The argument `day` is required.");
    mcp::testing::prompt("orders_review", json!({ "day": "2026-12-03" }))
        .await
        .assert_ok()
        .assert_see("Look at the orders of 2026-12-03.");
    mcp::testing::prompt("nothing", json!({}))
        .await
        .assert_has_errors();
}

#[laravel::test(app = create)]
async fn resources_are_listed_apart_from_templates(app: Application) {
    let resources = ask(
        &app,
        json!({ "jsonrpc": "2.0", "id": 1, "method": "resources/list" }),
    )
    .await;
    let templates = ask(
        &app,
        json!({ "jsonrpc": "2.0", "id": 2, "method": "resources/templates/list" }),
    )
    .await;
    let policy = resources["result"]["resources"]
        .as_array()
        .expect("resources")
        .iter()
        .find(|resource| resource["name"] == "returns_policy")
        .expect("the resource")
        .clone();

    assert_eq!(
        policy,
        json!({
            "uri": "app://resources/returns_policy",
            "name": "returns_policy",
            "title": "Returns policy",
            "description": "How returns are handled.",
            "mimeType": "text/markdown",
            "annotations": { "audience": ["assistant"], "priority": 0.8, "lastModified": "2026-12-03T09:00:00Z" },
        })
    );
    assert_eq!(
        templates["result"]["resourceTemplates"],
        json!([{ "uriTemplate": "shop://orders/{id}", "name": "order", "description": "One order.", "mimeType": "text/plain" }])
    );
}

#[laravel::test(app = create)]
async fn a_resource_is_read_at_its_address(app: Application) {
    let policy = ask(
        &app,
        json!({ "jsonrpc": "2.0", "id": 1, "method": "resources/read", "params": { "uri": "app://resources/returns_policy" } }),
    )
    .await;
    let logo = mcp::testing::resource("shop://logo").await;
    let missing = ask(
        &app,
        json!({ "jsonrpc": "2.0", "id": 2, "method": "resources/read", "params": { "uri": "shop://nothing" } }),
    )
    .await;

    assert_eq!(
        policy["result"]["contents"],
        json!([{ "uri": "app://resources/returns_policy", "mimeType": "text/markdown", "text": "# Returns\n\nWithin 30 days." }])
    );
    assert_eq!(
        logo.assert_ok().result()["contents"][0],
        json!({ "uri": "shop://logo", "mimeType": "image/png", "blob": "cG5n" })
    );
    assert_eq!(missing["error"]["code"], -32002);

    mcp::testing::resource("shop://orders/7")
        .await
        .assert_ok()
        .assert_see("Order 7, asked as \"shop://orders/7\"");
    mcp::testing::resource("shop://orders/8")
        .await
        .assert_has_errors()
        .assert_see("There is no such order.");
    mcp::testing::resource("shop://orders/7/../8")
        .await
        .assert_has_errors()
        .assert_dont_see("Order");
}

#[laravel::test(app = create)]
async fn a_handler_runs_inside_the_application(app: Application) {
    mcp::testing::tool("app_name", json!({}))
        .await
        .assert_ok()
        .assert_see("Shop");

    let answer = ask(&app, call(1, "app_name", json!({}))).await;
    assert_eq!(answer["result"]["content"][0]["text"], "Shop");
}
