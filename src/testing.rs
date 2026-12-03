//! Calls tools, prompts, and resources in tests, the way an agent would, without a client.
//!
//! ```
//! # use mcp::Tool;
//! # use serde_json::json;
//! # async fn test() {
//! mcp::register(
//!     Tool::new("orders_count", "How many orders were placed on a day.")
//!         .text("day", "The day, as YYYY-MM-DD.")
//!         .handle(|arguments| async move { Ok(json!({ "day": arguments["day"], "orders": 12 })) }),
//! );
//!
//! let answer = mcp::testing::tool("orders_count", json!({ "day": "2026-12-03" })).await;
//!
//! answer.assert_ok().assert_see("12");
//! assert_eq!(answer.structured()["orders"], 12);
//! # }
//! ```
//!
//! Tools that write can be called too: the server these functions ask allows writes.

use serde_json::{Value, json};

use crate::server::Server;

/// Calls a tool with its arguments.
pub async fn tool(name: &str, arguments: Value) -> Answered {
    ask(
        "tools/call",
        json!({ "name": name, "arguments": arguments }),
    )
    .await
}

/// Gets a prompt with its arguments.
pub async fn prompt(name: &str, arguments: Value) -> Answered {
    ask(
        "prompts/get",
        json!({ "name": name, "arguments": arguments }),
    )
    .await
}

/// Reads the resource at an address.
pub async fn resource(uri: &str) -> Answered {
    ask("resources/read", json!({ "uri": uri })).await
}

async fn ask(method: &str, params: Value) -> Answered {
    let answer = Server::new("testing", true)
        .answer(json!({ "jsonrpc": "2.0", "id": 1, "method": method, "params": params }))
        .await
        .unwrap_or_default();

    Answered { answer }
}

/// What the server answered, with assertions that panic with the answer when they fail.
#[derive(Debug, Clone)]
#[must_use]
pub struct Answered {
    answer: Value,
}

impl Answered {
    /// Whether the answer tells of an error: one the tool reported, or one of the protocol,
    /// such as an unknown name.
    pub fn is_error(&self) -> bool {
        self.answer["error"].is_object() || self.answer["result"]["isError"] == true
    }

    /// All the text of the answer: a tool's text contents, a prompt's messages, a resource's
    /// text, or the error's message.
    pub fn text(&self) -> String {
        let result = &self.answer["result"];
        let texts = [
            (&result["content"], "/text"),
            (&result["messages"], "/content/text"),
            (&result["contents"], "/text"),
        ];
        let mut text: Vec<&str> = texts
            .iter()
            .flat_map(|(list, pointer)| {
                list.as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|entry| entry.pointer(pointer)?.as_str())
            })
            .collect();
        text.extend(self.answer["error"]["message"].as_str());

        text.join("\n")
    }

    /// The structured data a tool answered with, or `null`.
    pub fn structured(&self) -> &Value {
        &self.answer["result"]["structuredContent"]
    }

    /// The whole result as the protocol sends it, or `null` after a protocol error.
    pub fn result(&self) -> &Value {
        &self.answer["result"]
    }

    /// Panics when the answer tells of an error.
    #[track_caller]
    pub fn assert_ok(&self) -> &Self {
        assert!(!self.is_error(), "expected no error, got: {}", self.answer);
        self
    }

    /// Panics unless the answer tells of an error.
    #[track_caller]
    pub fn assert_has_errors(&self) -> &Self {
        assert!(self.is_error(), "expected an error, got: {}", self.answer);
        self
    }

    /// Panics unless the answer's text holds the given text.
    #[track_caller]
    pub fn assert_see(&self, text: &str) -> &Self {
        assert!(
            self.text().contains(text),
            "expected to see `{text}` in: {}",
            self.answer
        );
        self
    }

    /// Panics when the answer's text holds the given text.
    #[track_caller]
    pub fn assert_dont_see(&self, text: &str) -> &Self {
        assert!(
            !self.text().contains(text),
            "expected not to see `{text}` in: {}",
            self.answer
        );
        self
    }
}
