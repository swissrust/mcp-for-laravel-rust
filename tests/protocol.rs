//! The protocol's newer parts: the stateless revision, callers and what they may do, limits,
//! answers that keep to their schema, completion, progress, cancellation, questions to the
//! user, and listening for changes.

use std::sync::Once;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::time::Duration;

use mcp::{Answer, Caller, Exchange, Form, Message, Prompt, Reply, Resource, Server, Tool};
use serde_json::{Value, json};

const VERSION: &str = "io.modelcontextprotocol/protocolVersion";
const CAPABILITIES: &str = "io.modelcontextprotocol/clientCapabilities";

static FINISHED: AtomicBool = AtomicBool::new(false);
static REFUNDS: AtomicU32 = AtomicU32::new(0);

/// Everything these tests call. Tools are registered for the whole process, so each test's
/// tools have names of their own, and servers are narrowed down to them with `only`.
fn register() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        for name in ["page_a", "page_b", "page_c", "page_d", "page_e"] {
            mcp::register(Tool::new(name, "One of five.").handle(|_| async { Ok(json!("ok")) }));
        }

        mcp::register(
            Tool::new("open_hours", "For everyone.").handle(|_| async { Ok(json!("9 to 5")) }),
        );
        mcp::register(
            Tool::new("secret_refund", "For those who may refund.")
                .requires("orders.refund")
                .writes()
                .handle(|_| async {
                    let caller = mcp::caller().ok_or("Nobody is calling.")?;
                    Ok(json!({ "refunded_by": caller.name() }))
                }),
        );
        mcp::prompt(
            Prompt::new("secret_prompt", "For those who may refund.")
                .requires("orders.refund")
                .handle(|_| async { Ok(vec![Message::user("Refund it.")]) }),
        );
        mcp::resource(
            Resource::new("secret_notes", "For those who may refund.")
                .uri("shop://secret-notes")
                .requires("orders.refund")
                .handle(|_| async { Ok("Notes.") }),
        );

        mcp::register(
            Tool::new("limited_export", "Twice a minute.")
                .limit(2, Duration::from_secs(60))
                .handle(|_| async { Ok(json!("exported")) }),
        );
        mcp::register(
            Tool::new("counted_ping", "Counted over all tools.")
                .handle(|_| async { Ok(json!("pong")) }),
        );

        let promised = json!({
            "type": "object",
            "properties": { "total": { "type": "integer" }, "currency": { "type": "string" } },
            "required": ["total", "currency"],
        });
        mcp::register(
            Tool::new("schema_total", "Keeps to what it promises, or not.")
                .choice(
                    "answer",
                    "What to answer with.",
                    &["right", "wrong", "text", "error"],
                )
                .output(promised)
                .handle(|arguments| async move {
                    match arguments["answer"].as_str() {
                        Some("right") => {
                            Ok(Reply::structured(json!({ "total": 12, "currency": "CHF" })))
                        }
                        Some("wrong") => Ok(Reply::structured(
                            json!({ "total": "twelve", "currency": "CHF" }),
                        )),
                        Some("text") => Ok(Reply::text("Twelve francs.")),
                        _ => Err("The shop is closed.".to_owned()),
                    }
                }),
        );

        mcp::prompt(
            Prompt::new("complete_review", "Reviews code.")
                .argument("language", "The language.")
                .optional_argument("framework", "The framework.")
                .complete("language", |typed, _| async move {
                    ["php", "python", "rust"]
                        .into_iter()
                        .filter(|language| language.starts_with(&typed))
                        .map(str::to_owned)
                        .collect()
                })
                .complete("framework", |typed, known| async move {
                    let frameworks: &[&str] = match known["language"].as_str() {
                        Some("php") => &["laravel", "symfony"],
                        Some("rust") => &["laravel-rust", "axum"],
                        _ => &[],
                    };
                    frameworks
                        .iter()
                        .filter(|framework| framework.starts_with(&typed))
                        .map(|framework| (*framework).to_owned())
                        .collect()
                })
                .handle(|_| async { Ok(vec![Message::user("Review it.")]) }),
        );
        mcp::prompt(
            Prompt::new("complete_many", "Suggests a lot.")
                .argument("number", "A number.")
                .complete("number", |_, _| async {
                    (0..250).map(|number| number.to_string()).collect()
                })
                .handle(|_| async { Ok(Vec::new()) }),
        );
        mcp::resource(
            Resource::new("complete_order", "An order.")
                .uri("shop://complete-orders/{id}")
                .complete("id", |typed, _| async move {
                    ["7", "70", "8"]
                        .into_iter()
                        .filter(|id| id.starts_with(&typed))
                        .map(str::to_owned)
                        .collect()
                })
                .handle(|asked| async move { Ok(format!("Order {}", asked["id"])) }),
        );

        mcp::register(
            Tool::new("slow_import", "Reports how far it is.").handle(|_| async {
                mcp::progress(1.0, Some(3.0), "Reading");
                mcp::progress(2.0, Some(3.0), "Writing");
                mcp::progress(3.0, Some(3.0), "");
                Ok(json!("imported"))
            }),
        );
        mcp::register(
            Tool::new("slow_forever", "Never finishes by itself.").handle(|_| async {
                tokio::time::sleep(Duration::from_secs(30)).await;
                FINISHED.store(true, Ordering::Release);
                Ok(json!("finished"))
            }),
        );

        mcp::register(
            Tool::new("ask_refund", "Refunds an order, after asking.")
                .integer("order", "The order.")
                .writes()
                .handle(|arguments| async move {
                    match mcp::answer("confirm") {
                        None => Ok(Reply::ask(
                            "confirm",
                            Form::new(format!("Refund order {}?", arguments["order"]))
                                .flag("sure", "Yes, refund it")
                                .optional_text("note", "A note for the customer"),
                        )),
                        Some(Answer::Accepted(form)) if form["sure"] == true => {
                            // Only one test refunds order 7, so only that one counts them.
                            if arguments["order"] == 7 {
                                REFUNDS.fetch_add(1, Ordering::AcqRel);
                            }
                            Ok(Reply::text(format!(
                                "Order {} is refunded.",
                                arguments["order"]
                            )))
                        }
                        Some(Answer::Accepted(_)) => {
                            Ok(Reply::text("Not sure, so nothing was refunded."))
                        }
                        Some(Answer::Declined) => {
                            Ok(Reply::text("Declined, so nothing was refunded."))
                        }
                        Some(Answer::Cancelled) => Ok(Reply::text("Nothing was refunded.")),
                    }
                }),
        );

        mcp::resource(
            Resource::new("listen_settings", "The shop's settings.")
                .uri("shop://listen-settings")
                .handle(|_| async { Ok("{}") }),
        );
    });
}

fn server(only: &[&str]) -> Server {
    register();
    Server::new("Shop", true).only(only.iter().copied())
}

/// A request as clients of the stateless revision write it.
fn modern(id: u64, method: &str, mut params: Value) -> Value {
    params["_meta"][VERSION] = json!("2026-07-28");
    if params["_meta"][CAPABILITIES].is_null() {
        params["_meta"][CAPABILITIES] = json!({});
    }
    json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params })
}

/// A request as clients of the revisions before write it, after their `initialize`.
fn legacy(id: u64, method: &str, params: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params })
}

async fn ask(server: &Server, message: Value) -> Value {
    server.answer(message).await.expect("an answer")
}

fn names(result: &Value, key: &str) -> Vec<String> {
    result[key]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|item| item["name"].as_str().map(str::to_owned))
        .collect()
}

#[tokio::test]
async fn the_server_tells_a_stateless_client_what_it_is() {
    let server = server(&["complete_*", "open_hours"]).instructions("Ask about the shop.");

    let discovered = ask(&server, modern(1, "server/discover", json!({}))).await;
    let result = &discovered["result"];

    assert_eq!(result["resultType"], "complete");
    assert_eq!(result["supportedVersions"][0], "2026-07-28");
    assert!(
        result["supportedVersions"]
            .as_array()
            .unwrap()
            .contains(&json!("2025-06-18"))
    );
    assert_eq!(
        result["capabilities"]["tools"],
        json!({ "listChanged": true })
    );
    assert_eq!(
        result["capabilities"]["prompts"],
        json!({ "listChanged": true })
    );
    assert_eq!(
        result["capabilities"]["resources"],
        json!({ "listChanged": true, "subscribe": true })
    );
    assert_eq!(result["capabilities"]["completions"], json!({}));
    assert_eq!(result["instructions"], "Ask about the shop.");
    assert_eq!(
        result["_meta"]["io.modelcontextprotocol/serverInfo"]["name"],
        "Shop"
    );
    assert!(result["ttlMs"].is_u64());
    assert_eq!(result["cacheScope"], "public");

    // A client of an earlier revision still introduces itself, and hears nothing of the new.
    let initialized = ask(
        &server,
        legacy(2, "initialize", json!({ "protocolVersion": "2025-06-18" })),
    )
    .await;
    assert_eq!(initialized["result"]["protocolVersion"], "2025-06-18");
    assert_eq!(initialized["result"]["capabilities"]["tools"], json!({}));
    assert!(initialized["result"]["resultType"].is_null());
    let unknown = ask(
        &server,
        legacy(3, "initialize", json!({ "protocolVersion": "1999-01-01" })),
    )
    .await;
    assert_eq!(unknown["result"]["protocolVersion"], "2025-11-25");
}

#[tokio::test]
async fn a_request_says_its_revision_or_is_told_which_exist() {
    let server = server(&["open_hours"]);
    let from_the_future = json!({
        "jsonrpc": "2.0", "id": 1, "method": "tools/list",
        "params": { "_meta": { VERSION: "2099-01-01", CAPABILITIES: {} } }
    });
    let without_capabilities = json!({
        "jsonrpc": "2.0", "id": 2, "method": "tools/list",
        "params": { "_meta": { VERSION: "2026-07-28" } }
    });

    let unsupported = ask(&server, from_the_future).await;
    let incomplete = ask(&server, without_capabilities).await;
    let initialize = ask(&server, modern(3, "initialize", json!({}))).await;
    let discover_without = ask(&server, legacy(4, "server/discover", json!({}))).await;

    assert_eq!(unsupported["error"]["code"], -32022);
    assert_eq!(unsupported["error"]["data"]["requested"], "2099-01-01");
    assert_eq!(unsupported["error"]["data"]["supported"][0], "2026-07-28");
    assert_eq!(incomplete["error"]["code"], -32602);
    assert_eq!(initialize["error"]["code"], -32601);
    assert!(
        initialize["error"]["message"]
            .as_str()
            .unwrap()
            .contains("server/discover")
    );
    assert_eq!(discover_without["error"]["code"], -32601);
}

#[tokio::test]
async fn lists_come_page_by_page_and_say_how_long_they_keep() {
    let server = server(&["page_*"]).page_size(2);

    let first = ask(&server, modern(1, "tools/list", json!({}))).await;
    let second = ask(
        &server,
        modern(
            2,
            "tools/list",
            json!({ "cursor": first["result"]["nextCursor"] }),
        ),
    )
    .await;
    let third = ask(
        &server,
        modern(
            3,
            "tools/list",
            json!({ "cursor": second["result"]["nextCursor"] }),
        ),
    )
    .await;

    assert_eq!(names(&first["result"], "tools"), ["page_a", "page_b"]);
    assert_eq!(names(&second["result"], "tools"), ["page_c", "page_d"]);
    assert_eq!(names(&third["result"], "tools"), ["page_e"]);
    assert!(third["result"]["nextCursor"].is_null());
    assert_eq!(first["result"]["resultType"], "complete");
    assert_eq!(first["result"]["ttlMs"], 300_000);
    assert_eq!(first["result"]["cacheScope"], "public");

    for cursor in [json!("not a cursor!"), json!(7)] {
        let refused = ask(
            &server,
            modern(4, "tools/list", json!({ "cursor": cursor })),
        )
        .await;
        assert_eq!(
            refused["error"],
            json!({ "code": -32602, "message": "Invalid cursor" })
        );
    }

    // Clients of earlier revisions get pages too, without what they don't know.
    let old = ask(&server, legacy(5, "tools/list", json!({}))).await;
    assert_eq!(names(&old["result"], "tools").len(), 2);
    assert!(old["result"]["nextCursor"].is_string());
    assert!(old["result"]["ttlMs"].is_null() && old["result"]["resultType"].is_null());
    assert_eq!(mcp::testing::client().of(server).tools().await.len(), 5);
}

#[tokio::test]
async fn a_missing_resource_is_said_the_way_each_revision_expects() {
    let server = server(&["listen_settings"]);

    let now = ask(
        &server,
        modern(1, "resources/read", json!({ "uri": "shop://nothing" })),
    )
    .await;
    let before = ask(
        &server,
        legacy(2, "resources/read", json!({ "uri": "shop://nothing" })),
    )
    .await;
    let found = ask(
        &server,
        modern(
            3,
            "resources/read",
            json!({ "uri": "shop://listen-settings" }),
        ),
    )
    .await;

    assert_eq!(now["error"]["code"], -32602);
    assert_eq!(now["error"]["message"], "Resource not found");
    assert_eq!(now["error"]["data"], json!({ "uri": "shop://nothing" }));
    assert_eq!(before["error"]["code"], -32002);
    assert_eq!(found["result"]["contents"][0]["text"], "{}");
    assert_eq!(found["result"]["resultType"], "complete");
    assert_eq!(
        (&found["result"]["ttlMs"], &found["result"]["cacheScope"]),
        (&json!(0), &json!("private"))
    );
}

#[tokio::test]
async fn what_needs_an_ability_is_only_there_for_callers_who_have_it() {
    let server = server(&["open_hours", "secret_*"]);
    let support = mcp::testing::client()
        .of(server.clone())
        .acting_as(Caller::new("support").allow(["orders.read"]));
    let finance = mcp::testing::client()
        .of(server.clone())
        .acting_as(Caller::new("finance").allow(["orders.*"]));

    assert_eq!(support.tools().await, ["open_hours"]);
    assert_eq!(finance.tools().await, ["open_hours", "secret_refund"]);

    // What a caller may not use doesn't exist for them: the answer is the same as for a typo.
    let refused = support.tool("secret_refund", json!({})).await;
    assert_eq!(refused.error()["code"], -32602);
    assert_eq!(
        refused.error()["message"],
        "There is no tool named `secret_refund`."
    );
    support
        .prompt("secret_prompt", json!({}))
        .await
        .assert_has_errors();
    support
        .resource("shop://secret-notes")
        .await
        .assert_has_errors();
    assert!(
        support.request("prompts/list", json!({})).await.result()["prompts"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    assert!(
        support.request("resources/list", json!({})).await.result()["resources"]
            .as_array()
            .unwrap()
            .is_empty()
    );

    let refunded = finance.tool("secret_refund", json!({})).await;
    assert_eq!(refunded.assert_ok().structured()["refunded_by"], "finance");
    finance.prompt("secret_prompt", json!({})).await.assert_ok();
    finance
        .resource("shop://secret-notes")
        .await
        .assert_ok()
        .assert_see("Notes.");

    // A list that depends on who asks must not be kept for somebody else.
    assert_eq!(
        finance.request("tools/list", json!({})).await.result()["cacheScope"],
        "private"
    );
    assert_eq!(
        support.request("tools/list", json!({})).await.result()["cacheScope"],
        "public"
    );
    // Somebody without a name is nobody in particular.
    let anonymous = server
        .answer_for(modern(9, "tools/list", json!({})), &Exchange::default())
        .await
        .unwrap();
    assert_eq!(names(&anonymous["result"], "tools"), ["open_hours"]);
}

#[tokio::test]
async fn a_caller_only_calls_so_often() {
    let limited = server(&["limited_export"]);
    let anna = mcp::testing::client()
        .of(limited.clone())
        .acting_as(Caller::trusted("limit-anna"));
    let ben = mcp::testing::client()
        .of(limited)
        .acting_as(Caller::trusted("limit-ben"));

    anna.tool("limited_export", json!({})).await.assert_ok();
    anna.tool("limited_export", json!({})).await.assert_ok();
    let third = anna.tool("limited_export", json!({})).await;
    third
        .assert_has_errors()
        .assert_see("at most 2 times in 60 seconds");
    assert!(
        third.result()["isError"] == true,
        "the agent can read why and wait"
    );
    ben.tool("limited_export", json!({})).await.assert_ok();

    // A limit over all tools counts every call of a caller.
    let counted = server(&["counted_ping", "open_hours"]).calls_a_minute(2);
    let carl = mcp::testing::client()
        .of(counted)
        .acting_as(Caller::trusted("limit-carl"));
    carl.tool("counted_ping", json!({})).await.assert_ok();
    carl.tool("open_hours", json!({})).await.assert_ok();
    carl.tool("counted_ping", json!({}))
        .await
        .assert_has_errors()
        .assert_see("called too often");
}

#[tokio::test]
async fn a_tool_keeps_to_the_answer_it_promises() {
    let client = mcp::testing::client().of(server(&["schema_total"]));

    let right = client
        .tool("schema_total", json!({ "answer": "right" }))
        .await;
    let wrong = client
        .tool("schema_total", json!({ "answer": "wrong" }))
        .await;
    let text = client
        .tool("schema_total", json!({ "answer": "text" }))
        .await;
    let error = client
        .tool("schema_total", json!({ "answer": "error" }))
        .await;

    assert_eq!(right.assert_ok().structured()["total"], 12);
    // The structured answer is there as text too, for clients that only read text.
    assert!(right.text().contains("\"currency\": \"CHF\""));
    wrong
        .assert_has_errors()
        .assert_see("`total` must be integer, but is a string");
    wrong.assert_see("a mistake in the tool");
    assert!(
        wrong.structured().is_null(),
        "what doesn't fit isn't passed on"
    );
    text.assert_has_errors()
        .assert_see("holds no structured data");
    // An error is an error, whatever was promised for success.
    error.assert_has_errors().assert_see("The shop is closed.");
    error.assert_dont_see("promised");
}

#[tokio::test]
async fn arguments_are_suggested_while_they_are_typed() {
    let server = server(&["complete_*"]);
    let client = mcp::testing::client().of(server.clone());

    assert_eq!(
        client.complete("complete_review", "language", "p").await,
        ["php", "python"]
    );
    assert_eq!(
        client
            .complete("complete_review", "language", "")
            .await
            .len(),
        3
    );
    assert!(
        client
            .complete("complete_review", "language", "x")
            .await
            .is_empty()
    );
    assert!(
        client
            .complete("complete_review", "unknown", "p")
            .await
            .is_empty()
    );

    // What is already filled in narrows the suggestions down.
    let params = json!({
        "ref": { "type": "ref/prompt", "name": "complete_review" },
        "argument": { "name": "framework", "value": "lar" },
        "context": { "arguments": { "language": "rust" } },
    });
    let narrowed = client.request("completion/complete", params).await;
    assert_eq!(
        narrowed.result()["completion"],
        json!({ "values": ["laravel-rust"], "total": 1, "hasMore": false })
    );
    assert_eq!(narrowed.result()["resultType"], "complete");

    let many = client.request(
        "completion/complete",
        json!({ "ref": { "type": "ref/prompt", "name": "complete_many" }, "argument": { "name": "number", "value": "" } }),
    );
    let many = many.await;
    assert_eq!(
        many.result()["completion"]["values"]
            .as_array()
            .unwrap()
            .len(),
        100
    );
    assert_eq!(
        (
            &many.result()["completion"]["total"],
            &many.result()["completion"]["hasMore"]
        ),
        (&json!(250), &json!(true))
    );

    let placeholder = client.request(
        "completion/complete",
        json!({ "ref": { "type": "ref/resource", "uri": "shop://complete-orders/{id}" }, "argument": { "name": "id", "value": "7" } }),
    );
    assert_eq!(
        placeholder.await.result()["completion"]["values"],
        json!(["7", "70"])
    );

    for params in [
        json!({ "ref": { "type": "ref/prompt", "name": "nothing" }, "argument": { "name": "x", "value": "" } }),
        json!({ "ref": { "type": "ref/resource", "uri": "shop://nothing/{id}" }, "argument": { "name": "id", "value": "" } }),
        json!({ "ref": { "type": "ref/else" }, "argument": { "name": "x", "value": "" } }),
        json!({ "ref": { "type": "ref/prompt", "name": "complete_review" }, "argument": { "name": "language" } }),
    ] {
        assert_eq!(
            client.request("completion/complete", params).await.error()["code"],
            -32602
        );
    }
    // Clients of earlier revisions complete the same way.
    let old = ask(&server, legacy(1, "completion/complete", json!({
        "ref": { "type": "ref/prompt", "name": "complete_review" }, "argument": { "name": "language", "value": "r" }
    }))).await;
    assert_eq!(old["result"]["completion"]["values"], json!(["rust"]));
}

#[tokio::test]
async fn a_long_tool_tells_how_far_it_is() {
    let server = server(&["slow_import"]);
    let (exchange, mut notifications) = Exchange::trusted().streaming();
    let asked = modern(
        1,
        "tools/call",
        json!({ "name": "slow_import", "_meta": { "progressToken": "import-1" } }),
    );

    let answer = server.answer_for(asked, &exchange).await.unwrap();

    let mut told = Vec::new();
    while let Ok(notification) = notifications.try_recv() {
        told.push(notification);
    }
    assert_eq!(answer["result"]["content"][0]["text"], "imported");
    assert_eq!(told.len(), 3);
    assert_eq!(told[0]["method"], "notifications/progress");
    assert_eq!(
        told[0]["params"],
        json!({ "progressToken": "import-1", "progress": 1.0, "total": 3.0, "message": "Reading" })
    );
    assert_eq!(
        told[2]["params"],
        json!({ "progressToken": "import-1", "progress": 3.0, "total": 3.0 })
    );

    // A client that didn't ask for progress is told nothing.
    let (exchange, mut notifications) = Exchange::trusted().streaming();
    server
        .answer_for(
            modern(2, "tools/call", json!({ "name": "slow_import" })),
            &exchange,
        )
        .await
        .unwrap();
    assert!(notifications.try_recv().is_err());
}

#[tokio::test]
async fn a_client_that_gives_up_stops_the_tool() {
    let server = server(&["slow_forever"]);
    let exchange = Exchange::trusted();
    let cancelling = exchange.clone();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(50)).await;
        cancelling.cancel();
    });

    let started = std::time::Instant::now();
    let answer = server
        .answer_for(
            modern(1, "tools/call", json!({ "name": "slow_forever" })),
            &exchange,
        )
        .await;

    assert!(
        answer.is_none(),
        "nothing is answered to a request that was cancelled"
    );
    assert!(started.elapsed() < Duration::from_secs(5));
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert!(
        !FINISHED.load(Ordering::Acquire),
        "the handler was stopped, not left running"
    );

    // A handler that takes too long is stopped too, and the agent is told.
    let impatient = server.timeout(Duration::from_millis(50));
    let late = ask(
        &impatient,
        modern(2, "tools/call", json!({ "name": "slow_forever" })),
    )
    .await;
    assert_eq!(late["result"]["isError"], true);
}

#[tokio::test]
async fn a_tool_asks_the_user_and_goes_on_with_the_answer() {
    let server = server(&["ask_refund"]);
    let anna = Exchange::from(Caller::trusted("ask-anna"));
    let can_ask = json!({ "_meta": { CAPABILITIES: { "elicitation": {} } } });
    let call = |id: u64, order: u64, more: Value| {
        let mut params = can_ask.clone();
        params["name"] = json!("ask_refund");
        params["arguments"] = json!({ "order": order });
        for (key, value) in more.as_object().into_iter().flatten() {
            params[key] = value.clone();
        }
        modern(id, "tools/call", params)
    };
    let before = REFUNDS.load(Ordering::Acquire);

    // The first try doesn't refund: it asks.
    let asked = server
        .answer_for(call(1, 7, json!({})), &anna)
        .await
        .unwrap();
    let result = &asked["result"];
    assert_eq!(result["resultType"], "input_required");
    let question = &result["inputRequests"]["confirm"];
    assert_eq!(question["method"], "elicitation/create");
    assert_eq!(question["params"]["mode"], "form");
    assert_eq!(question["params"]["message"], "Refund order 7?");
    assert_eq!(
        question["params"]["requestedSchema"]["required"],
        json!(["sure"])
    );
    let state = result["requestState"].clone();
    assert!(state.is_string());
    assert_eq!(REFUNDS.load(Ordering::Acquire), before);

    // The second try brings the answer, and the state the server signed.
    let accepted = json!({ "confirm": { "action": "accept", "content": { "sure": true } } });
    let retried = call(
        2,
        7,
        json!({ "inputResponses": accepted, "requestState": state }),
    );
    let done = server.answer_for(retried, &anna).await.unwrap();
    assert_eq!(done["result"]["resultType"], "complete");
    assert_eq!(done["result"]["content"][0]["text"], "Order 7 is refunded.");
    assert_eq!(REFUNDS.load(Ordering::Acquire), before + 1);

    // The answer is only good for the call it was given for, by the caller it was given to.
    let other_order = call(
        3,
        8,
        json!({ "inputResponses": accepted, "requestState": state }),
    );
    let other_caller = call(
        4,
        7,
        json!({ "inputResponses": accepted, "requestState": state }),
    );
    let without_state = call(5, 7, json!({ "inputResponses": accepted }));
    let changed_state = call(
        6,
        7,
        json!({ "inputResponses": accepted, "requestState": "9999999999.00" }),
    );
    let ben = Exchange::from(Caller::trusted("ask-ben"));
    for (request, exchange) in [
        (other_order, &anna),
        (other_caller, &ben),
        (without_state, &anna),
        (changed_state, &anna),
    ] {
        let refused = server.answer_for(request, exchange).await.unwrap();
        assert_eq!(refused["error"]["code"], -32602, "{refused}");
    }
    assert_eq!(
        REFUNDS.load(Ordering::Acquire),
        before + 1,
        "nothing was refunded on a forged answer"
    );

    // A user may say no.
    let declined = json!({ "confirm": { "action": "decline" } });
    let no = server
        .answer_for(
            call(
                7,
                7,
                json!({ "inputResponses": declined, "requestState": state }),
            ),
            &anna,
        )
        .await
        .unwrap();
    assert_eq!(
        no["result"]["content"][0]["text"],
        "Declined, so nothing was refunded."
    );
}

#[tokio::test]
async fn a_client_that_cannot_ask_its_user_is_told_so() {
    let server = server(&["ask_refund"]);
    let arguments = json!({ "name": "ask_refund", "arguments": { "order": 7 } });

    let modern_client = ask(&server, modern(1, "tools/call", arguments.clone())).await;
    let legacy_client = ask(&server, legacy(2, "tools/call", arguments)).await;

    assert_eq!(modern_client["error"]["code"], -32021);
    assert_eq!(
        modern_client["error"]["data"],
        json!({ "requiredCapabilities": { "elicitation": {} } })
    );
    assert_eq!(legacy_client["result"]["isError"], true);
    assert!(
        legacy_client["result"]["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("can't ask its user")
    );

    // The test client does the going back and forth itself.
    let sure = mcp::testing::client()
        .of(server.clone())
        .answering("confirm", json!({ "sure": true }));
    sure.tool("ask_refund", json!({ "order": 3 }))
        .await
        .assert_ok()
        .assert_see("Order 3 is refunded.");
    let unsure = mcp::testing::client()
        .of(server.clone())
        .declining("confirm");
    unsure
        .tool("ask_refund", json!({ "order": 3 }))
        .await
        .assert_see("Declined");
    let unprepared = mcp::testing::client()
        .of(server)
        .answering("something-else", json!({}));
    let asked = unprepared.tool("ask_refund", json!({ "order": 3 })).await;
    assert_eq!(
        asked.question("confirm").unwrap()["message"],
        "Refund order 3?"
    );
}

#[tokio::test]
async fn a_client_that_listens_hears_what_changes() {
    let server = server(&["listen_settings", "open_hours"]);
    let (exchange, mut heard) = Exchange::trusted().streaming();
    let listening = exchange.clone();
    let wanted = json!({ "notifications": {
        "toolsListChanged": true,
        "resourceSubscriptions": ["shop://listen-settings", "shop://not-there"],
    } });
    let listen = tokio::spawn(async move {
        server
            .answer_for(modern(41, "subscriptions/listen", wanted), &listening)
            .await
    });

    let acknowledged = heard.recv().await.unwrap();
    assert_eq!(
        acknowledged["method"],
        "notifications/subscriptions/acknowledged"
    );
    assert_eq!(
        acknowledged["params"]["_meta"]["io.modelcontextprotocol/subscriptionId"],
        41
    );
    // Only what the server can keep is promised: a resource that isn't there isn't watched.
    assert_eq!(
        acknowledged["params"]["notifications"],
        json!({ "toolsListChanged": true, "resourceSubscriptions": ["shop://listen-settings"] })
    );

    mcp::prompts_changed();
    mcp::resource_updated("shop://something-else");
    mcp::tools_changed();
    mcp::resource_updated("shop://listen-settings");

    let tools = heard.recv().await.unwrap();
    let resource = heard.recv().await.unwrap();
    assert_eq!(tools["method"], "notifications/tools/list_changed");
    assert_eq!(
        tools["params"]["_meta"]["io.modelcontextprotocol/subscriptionId"],
        41
    );
    assert_eq!(resource["method"], "notifications/resources/updated");
    assert_eq!(resource["params"]["uri"], "shop://listen-settings");
    assert!(
        heard.try_recv().is_err(),
        "what wasn't asked for isn't told"
    );

    exchange.cancel();
    assert!(listen.await.unwrap().is_none());

    // Listening needs somewhere to write to.
    let nowhere = ask(
        &self::server(&["open_hours"]),
        modern(42, "subscriptions/listen", json!({})),
    )
    .await;
    assert_eq!(nowhere["error"]["code"], -32601);
}
